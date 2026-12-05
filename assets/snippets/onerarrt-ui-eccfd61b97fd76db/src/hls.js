// Minimal Media Source player for the server's fMP4 HLS playlists.
//
// Rune owns a hidden <video>; this module feeds it a MediaSource object URL and appends only
// complete fMP4 segments. The Rust side gives us the player clock so we can keep a bounded
// lead and drop old buffered ranges.

const LEAD_SECONDS = 30;
const KEEP_BEHIND_SECONDS = 120;
const sources = new Map();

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
    const response = await fetch(state.playlistUrl, { cache: "no-store", signal: abortSignal(state) });
    if (!response.ok) {
        state.lastError = `playlist ${response.status}`;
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

async function fetchBytes(url, state) {
    const response = await fetch(url, { cache: "no-store", signal: abortSignal(state) });
    if (!response.ok) throw new Error(`segment ${response.status}`);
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
