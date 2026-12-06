import assert from "node:assert/strict";
import { test } from "node:test";
import { parseVtt } from "./hls.js";

test("parseVtt reads cue times, settings and markup", () => {
    const cues = parseVtt(
        "WEBVTT\r\n\r\n1\r\n00:00:01.500 --> 00:00:03.000 align:start\r\n<i>Hello</i>\r\nworld\r\n\r\n" +
            "01:02.000 --> 01:04.250\nSecond\n\nNOTE skipped\n",
    );
    assert.deepEqual(cues, [
        { start: 1.5, end: 3, text: "Hello\nworld" },
        { start: 62, end: 64.25, text: "Second" },
    ]);
});
