// Minimal Media Source player for the server's fMP4 HLS playlists.
//
// Rune owns a hidden <video>; this module feeds it a MediaSource object URL and appends only
// complete fMP4 segments. The Rust side gives us the player clock so we can keep a bounded
// lead and drop old buffered ranges.

const LEAD_SECONDS = 30;
const KEEP_BEHIND_SECONDS = 120;
const sources = new Map();

// Capability report for the server's direct-play and remux decision.
export function clientCapabilities() {
    const supported = (type) => {
        try { return MediaSource.isTypeSupported(type); } catch { return false; }
    };
    return JSON.stringify({
        mp4: true,
        h264: supported('video/mp4; codecs="avc1.42E01E"'),
        aac: supported('video/mp4; codecs="mp4a.40.2"'),
        hdr: !!(window.matchMedia && window.matchMedia("(dynamic-range: high)").matches),
    });
}

export function createHlsSource(playlistUrl, duration) {
    const media = new MediaSource();
    const url = URL.createObjectURL(media);
    const state = {
        media,
        url,
        playlistUrl: new URL(playlistUrl, window.location.href).href,
        duration: duration > 0 ? duration : 0,
        playhead: 0,
        segments: [],
        next: 0,
        fetchedEnd: 0,
        init: null,
        appendedInit: false,
        sourceBuffer: null,
        controller: new AbortController(),
        ended: false,
        aborted: false,
        pumping: false,
        seeking: false,
        lastError: "",
    };
    sources.set(url, state);
    media.addEventListener("sourceopen", () => {
        if (state.duration > 0) {
            try { media.duration = state.duration; } catch {}
        }
        void pump(state);
    }, { once: true });
    return url;
}

export function setHlsPlayhead(url, seconds) {
    const state = sources.get(url);
    if (!state || !Number.isFinite(seconds)) return;
    state.playhead = Math.max(0, seconds);
    // A seek past everything fetched makes the pump jump to the target segment. A seek inside
    // the buffered range is left to the browser.
    if (state.playhead > state.fetchedEnd + 1) state.seeking = true;
    trim(state);
}

export function disposeHlsSource(url) {
    const state = sources.get(url);
    if (!state) return;
    state.aborted = true;
    try { state.controller.abort(); } catch {}
    sources.delete(url);
    try { URL.revokeObjectURL(url); } catch {}
}

async function pump(state) {
    if (state.pumping) return;
    state.pumping = true;
    try {
        if (!state.sourceBuffer) {
            const mime = pickMime();
            if (!mime) throw new Error("MSE has no H.264/AAC SourceBuffer");
            state.sourceBuffer = state.media.addSourceBuffer(mime);
        }
        while (!state.aborted) {
            if (state.segments.length === 0 || state.next >= state.segments.length) {
                const grew = await loadPlaylist(state);
                if (state.next >= state.segments.length) {
                    if (state.ended && state.media.readyState === "open") {
                        state.media.endOfStream();
                        break;
                    }
                    if (!grew) await sleep(400);
                    continue;
                }
            }
            const segment = state.segments[state.next];
            if (!segment) { state.next += 1; continue; }
            if (state.next > 0 && segment.start > state.playhead + LEAD_SECONDS && !state.seeking) {
                await sleep(200);
                continue;
            }
            if (state.seeking) {
                state.next = nearestSegment(state.segments, state.playhead);
                state.seeking = false;
                continue;
            }
            if (!state.appendedInit) {
                if (state.init) {
                    await append(state, await fetchBytes(state.init, state));
                }
                state.appendedInit = true;
            }
            await append(state, await fetchBytes(segment.url, state));
            state.fetchedEnd = Math.max(state.fetchedEnd, segment.start + segment.duration);
            state.next += 1;
            trim(state);
        }
    } catch (error) {
        state.lastError = String(error);
        if (!state.aborted) console.error("rune hls:", error);
        try {
            if (state.media.readyState === "open") state.media.endOfStream("network");
        } catch {}
    } finally {
        state.pumping = false;
    }
}

async function loadPlaylist(state) {
    let response;
    try {
        response = await fetchWithRetry(state.playlistUrl, state);
    } catch (error) {
        state.lastError = `playlist ${error}`;
        return false;
    }
    const text = await response.text();
    const parsed = parsePlaylist(text, state.playlistUrl);
    if (parsed.init) state.init = parsed.init;
    if (parsed.end && !state.ended) state.ended = true;
    const before = state.segments.length;
    for (const segment of parsed.segments) {
        const known = state.segments.some((entry) => entry.url === segment.url);
        if (!known) state.segments.push(segment);
    }
    return state.segments.length > before;
}

function parsePlaylist(text, base) {
    let init = null;
    let end = false;
    let duration = 0;
    let pending = null;
    const segments = [];
    for (const raw of text.split("\n")) {
        const line = raw.trim();
        if (!line) continue;
        if (line.startsWith("#EXT-X-MAP:")) {
            const match = line.match(/URI="([^"]+)"/);
            if (match) init = new URL(match[1], base).href;
        } else if (line === "#EXT-X-ENDLIST") {
            end = true;
        } else if (line.startsWith("#EXTINF:")) {
            pending = Number.parseFloat(line.slice(8));
        } else if (!line.startsWith("#")) {
            const length = Number.isFinite(pending) ? pending : 0;
            segments.push({ url: new URL(line, base).href, start: duration, duration: length });
            duration += length;
            pending = null;
        }
    }
    return { init, end, segments };
}

function nearestSegment(segments, time) {
    let best = 0;
    for (let index = 0; index < segments.length; index += 1) {
        if (segments[index].start <= time + 0.001) best = index;
        else break;
    }
    return best;
}

function trim(state) {
    const buffer = state.sourceBuffer;
    if (!buffer || buffer.updating || state.aborted) return;
    if (state.playhead <= KEEP_BEHIND_SECONDS) return;
    try {
        const held = buffer.buffered;
        if (held.length > 0 && held.start(0) < state.playhead - KEEP_BEHIND_SECONDS - 1) {
            buffer.remove(0, state.playhead - KEEP_BEHIND_SECONDS);
        }
    } catch {}
}

function append(state, bytes) {
    return new Promise((resolve, reject) => {
        const buffer = state.sourceBuffer;
        if (!buffer || state.aborted) { resolve(); return; }
        const done = () => {
            buffer.removeEventListener("updateend", done);
            buffer.removeEventListener("error", failed);
            resolve();
        };
        const failed = () => {
            buffer.removeEventListener("updateend", done);
            buffer.removeEventListener("error", failed);
            reject(new Error("SourceBuffer append failed"));
        };
        buffer.addEventListener("updateend", done, { once: true });
        buffer.addEventListener("error", failed, { once: true });
        try {
            buffer.appendBuffer(bytes);
        } catch (error) {
            buffer.removeEventListener("updateend", done);
            buffer.removeEventListener("error", failed);
            // Quota is the common case: free the oldest buffered range and let the pump retry.
            if (error && error.name === "QuotaExceededError") {
                trim(state);
                setTimeout(() => resolve(), 200);
            } else {
                reject(error);
            }
        }
    });
}

// Retry a failed request with exponential backoff so a short network drop does
// not end the media pipeline.
async function fetchWithRetry(url, state, attempts = 4) {
    let last = new Error("request failed");
    for (let attempt = 0; attempt < attempts; attempt += 1) {
        if (state.aborted) throw last;
        try {
            const response = await fetch(url, { cache: "no-store", signal: abortSignal(state) });
            if (response.ok) return response;
            last = new Error(`HTTP ${response.status}`);
        } catch (error) {
            if (state.aborted) throw error;
            last = error;
        }
        await sleep(250 * 2 ** attempt);
    }
    throw last;
}

async function fetchBytes(url, state) {
    const response = await fetchWithRetry(url, state);
    return response.arrayBuffer();
}

function abortSignal(state) {
    state.controller ||= new AbortController();
    return state.controller.signal;
}

function pickMime() {
    const candidates = [
        'video/mp4; codecs="avc1.640028,mp4a.40.2"',
        'video/mp4; codecs="avc1.4d401f,mp4a.40.2"',
        'video/mp4; codecs="avc1.42E01E,mp4a.40.2"',
        'video/mp4; codecs="avc1.640028"',
        'video/mp4; codecs="avc1.4d401f"',
        'video/mp4; codecs="avc1.42E01E"',
    ];
    for (const candidate of candidates) {
        if (MediaSource.isTypeSupported(candidate)) return candidate;
    }
    return null;
}

function sleep(ms) {
    return new Promise((resolve) => setTimeout(resolve, ms));
}

export function hlsBuffered(url) {
    const state = sources.get(url);
    return state ? state.fetchedEnd : 0;
}

// ---- app-owned video surface -------------------------------------------------

let videoEl = null;
let surfaceSource = null;
let subtitleTrack = null;
let lastRect = [0, 0, 0, 0];

// Cues render over the app-owned video, so keep them readable on any picture.
if (typeof document !== "undefined") {
    const style = document.createElement("style");
    style.textContent =
        "video::cue{background:rgba(0,0,0,.75);color:#fff;font-size:24px;font-family:sans-serif;line-height:1.35}";
    document.head.appendChild(style);
}

export function mountVideo(playlistUrl, duration, direct, title) {
    unmountVideo();
    videoEl = document.createElement("video");
    videoEl.muted = true;
    videoEl.playsInline = true;
    videoEl.preload = "auto";
    videoEl.style.cssText =
        "position:fixed;left:0;top:0;width:1px;height:1px;display:none;background:#000;z-index:20;pointer-events:none;opacity:0";
    videoEl.addEventListener("playing", () => {
        if (videoEl) videoEl.style.opacity = "1";
    });
    document.body.appendChild(videoEl);
    setVideoRect(...lastRect);
    if (direct) {
        videoEl.src = playlistUrl;
    } else {
        surfaceSource = createHlsSource(playlistUrl, duration);
        videoEl.src = surfaceSource;
    }
    videoEl.addEventListener("fullscreenchange", () => {
        if (videoEl) videoEl.controls = document.fullscreenElement === videoEl;
    });
    videoEl.play().catch(() => {});
    setMediaSession(title);
    return true;
}

export function unmountVideo() {
    subtitleTrack = null;
    if (videoEl) {
        videoEl.pause();
        videoEl.removeAttribute("src");
        videoEl.load();
        videoEl.remove();
        videoEl = null;
    }
    if (surfaceSource) {
        disposeHlsSource(surfaceSource);
        surfaceSource = null;
    }
}

export function setVideoRect(x, y, w, h) {
    // Hiding the surface keeps the last real rectangle so the next mounted video
    // appears in the same place without waiting for another layout pass.
    if (w > 0 && h > 0) lastRect = [x, y, w, h];
    if (!videoEl) return;
    videoEl.style.left = `${x}px`;
    videoEl.style.top = `${y}px`;
    videoEl.style.width = `${Math.max(0, w)}px`;
    videoEl.style.height = `${Math.max(0, h)}px`;
    videoEl.style.display = w > 0 && h > 0 ? "block" : "none";
}

export function videoPlay() { videoEl?.play().catch(() => {}); }
export function videoPause() { videoEl?.pause(); }
export function videoSeek(seconds) { if (videoEl) videoEl.currentTime = Math.max(0, seconds); }
export function videoTime() { return videoEl ? videoEl.currentTime : 0; }
export function videoIsPlaying() { return !!videoEl && !videoEl.paused && !videoEl.ended; }
export function videoSetVolume(value) { if (videoEl) videoEl.volume = Math.min(1, Math.max(0, value)); }
export function videoSetMuted(muted) { if (videoEl) videoEl.muted = !!muted; }
export function videoSetRate(rate) { if (videoEl) videoEl.playbackRate = rate; }
export function videoSetSubtitle(url) {
    if (!videoEl) return;
    if (subtitleTrack) {
        subtitleTrack.remove();
        subtitleTrack = null;
    }
    if (!url) return;
    const track = document.createElement("track");
    track.kind = "subtitles";
    track.label = "Subtitles";
    track.srclang = "und";
    track.src = url;
    track.default = true;
    track.addEventListener("load", () => {
        if (track.track) track.track.mode = "showing";
    });
    videoEl.appendChild(track);
    subtitleTrack = track;
}
export function videoBuffered() {
    if (!videoEl || !videoEl.buffered.length) return 0;
    return videoEl.buffered.end(videoEl.buffered.length - 1);
}
export function videoSourceError() {
    const state = surfaceSource ? sources.get(surfaceSource) : null;
    return state ? state.lastError : "";
}

export function videoState() {
    if (!videoEl) return "idle";
    if (videoEl.error) return `failed:${videoEl.error.message}`;
    if (videoEl.ended) return "ended";
    if (!videoEl.paused) return "playing";
    return videoEl.readyState >= 2 ? "ready" : "loading";
}
export function videoSetPlayhead(seconds) {
    if (surfaceSource) setHlsPlayhead(surfaceSource, seconds);
}
export function videoRequestFullscreen() {
    videoEl?.requestFullscreen?.().catch(() => {});
}
export function videoRequestPictureInPicture() {
    videoEl?.requestPictureInPicture?.().catch(() => {});
}

function setMediaSession(title) {
    if (!("mediaSession" in navigator)) return;
    try {
        navigator.mediaSession.metadata = new MediaMetadata({ title: title || "onerarrt" });
        navigator.mediaSession.setActionHandler("play", () => videoPlay());
        navigator.mediaSession.setActionHandler("pause", () => videoPause());
        navigator.mediaSession.setActionHandler("seekbackward", (details) => videoSeek(videoTime() - (details.seekOffset || 10)));
        navigator.mediaSession.setActionHandler("seekforward", (details) => videoSeek(videoTime() + (details.seekOffset || 30)));
        navigator.mediaSession.setActionHandler("seekto", (details) => { if (details.seekTime != null) videoSeek(details.seekTime); });
    } catch {}
}
