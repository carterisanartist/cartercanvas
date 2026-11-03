#!/usr/bin/env python3
"""Exports a review walkthrough's screen recording with the share sheet's people row blurred.

    tools/redact-share-sheet.py RESULT.xcresult OUT.mp4

On a real iPhone the system share sheet's first row suggests people (names and photos from the
owner's Messages and AirDrop), which have no place in a video sent to App Review. The walkthrough
test marks each time the sheet is up with a `redact.begin X Y W H WINDOW_WIDTH` activity (the row,
in window points) and a `redact.end` activity; this blurs that row in between. The sheet slides in
before the first mark and out after the second, so around both it blurs everything below the row's
top, where the row passes. Needs ffmpeg and Xcode's xcresulttool.
"""

import json
import os
import subprocess
import sys
import tempfile

# How long the sheet takes to slide in before the test sees it, and out after the swipe.
SLIDE_IN, SLIDE_OUT = 1.2, 1.0


def run(*args):
    return subprocess.run(args, capture_output=True, check=True, text=True).stdout


def recording(result, into):
    """The recording's path, its start time and its test's identifier."""
    run("xcrun", "xcresulttool", "export", "attachments", "--path", result, "--output-path", into)
    with open(os.path.join(into, "manifest.json")) as f:
        manifest = json.load(f)
    for test in manifest:
        for attachment in test.get("attachments", []):
            if attachment["exportedFileName"].endswith(".mp4"):
                return os.path.join(into, attachment["exportedFileName"]), attachment["timestamp"], test["testIdentifier"]
    sys.exit(f"{result} has no screen recording")


def marks(result, test_id):
    """(time, title) of every activity, depth first."""
    tree = json.loads(run("xcrun", "xcresulttool", "get", "test-results", "activities", "--path", result, "--test-id", test_id, "--compact"))
    out = []

    def walk(node):
        out.append((node.get("startTime", 0.0), node.get("title", "")))
        for child in node.get("childActivities", []):
            walk(child)

    for test_run in tree.get("testRuns", []):
        for activity in test_run.get("activities", []):
            walk(activity)
    return out


def video_size(path):
    w, h = run("ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", path).strip().split(",")
    return int(w), int(h)


def video_duration(path):
    return float(run("ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path).strip())


def even(v):
    return max(2, int(v) // 2 * 2)


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    result, out = sys.argv[1], sys.argv[2]
    with tempfile.TemporaryDirectory() as tmp:
        video, start, test_id = recording(result, tmp)
        width, height = video_size(video)
        shown, begun = [], None
        for t, title in marks(result, test_id):
            parts = title.split()
            if parts[:1] == ["redact.begin"] and len(parts) == 6:
                x, y, w, h, window = map(float, parts[1:])
                if window <= 0 or w < 10 or h < 10 or y >= window * height / width:
                    sys.exit(f"the walkthrough marked an unusable share sheet row: {title}")
                begun = (t - start, [v * width / window for v in (x, y, w, h)])
            elif parts[:1] == ["redact.end"] and begun:
                shown.append((begun[0], t - start, begun[1]))
                begun = None
        if begun:
            shown.append((begun[0], video_duration(video), begun[1]))
        if not shown:
            sys.exit("the walkthrough marked no share sheet (redact.begin / redact.end)")

        chains, overlays, label = [], [], "0:v"
        for i, (a, b, (x, y, w, h)) in enumerate(shown):
            x, y = max(0, int(x)) // 2 * 2, max(0, int(y)) // 2 * 2
            w, h = even(min(w, width - x)), even(min(h, height - y))
            below = even(height - y)
            chains.append(f"[0:v]crop={w}:{h}:{x}:{y},boxblur=40:4[row{i}]")
            chains.append(f"[0:v]crop={width}:{below}:0:{y},boxblur=40:4[low{i}]")
            sliding = f"between(t,{a - SLIDE_IN:.2f},{a:.2f})+between(t,{b:.2f},{b + SLIDE_OUT:.2f})"
            overlays.append(f"[{label}][low{i}]overlay=0:{y}:enable='{sliding}'[s{i}]")
            overlays.append(f"[s{i}][row{i}]overlay={x}:{y}:enable='between(t,{a:.2f},{b:.2f})'[v{i}]")
            label = f"v{i}"
        graph = ";".join(chains + overlays)
        subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-i", video, "-filter_complex", graph, "-map", f"[{label}]", "-map", "0:a?",
             "-c:v", "libx264", "-crf", "18", "-preset", "medium", "-pix_fmt", "yuv420p", "-movflags", "+faststart",
             "-c:a", "copy", out],
            check=True,
        )
        for a, b, _ in shown:
            print(f"blurred the share sheet's people row from {a - SLIDE_IN:.1f}s to {b + SLIDE_OUT:.1f}s")


if __name__ == "__main__":
    main()
