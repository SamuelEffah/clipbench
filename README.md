# Clipbench

A local browser editor that turns long videos into Shorts and publishes them to YouTube.
Everything runs on your Mac. Nothing leaves it except what you choose to upload.

## Features

- Pull in a video from a link, a file, or a live YouTube or Twitch stream
- Find the moments worth cutting from speech, sound, motion and scene cuts, ranked by a local model
- Learn from what you keep, skip and publish, including per-second audience retention
- Cut, caption, lay out and grade on a lane timeline with a phone-shaped preview
- Render 1080x1920 Shorts with FFmpeg and upload them as unlisted, straight from the editor

## Requirements

- macOS with [Homebrew](https://brew.sh)
- Optional: [Ollama](https://ollama.com) for model-ranked suggestions
- Optional: a Google Cloud OAuth client (Desktop app) for YouTube publishing

## Quick start

```sh
./setup.sh
./start.sh
```

Setup installs Python and FFmpeg (`ffmpeg-full`, the build with caption filters) through
Homebrew, uses the first working Python 3.10 or newer it finds, creates `.venv`, and
creates the `workspace/` folder. It is safe to rerun.
The app opens at `http://127.0.0.1:8765`.

```sh
./setup.sh --ai                    # speech to text, vocal separation, person tracking
./start.sh --port 8766 --no-open   # another port, no browser window
```

Run `./setup.sh --ai` before finding clips. Without it there is no speech engine, and
listening either stops with a hint or, if a `whisper` command is on your PATH, runs on
the CPU and takes minutes per video.

### Find clips with a prompt

Click **Find clips** for standard suggestions. Shift-click it, or focus the
button and press Shift+Enter, to search the video’s dialogue with a prompt, such as
“Find clips where LeBron James is mentioned.” Exact mentions use the transcript
directly. Broader prompts use a local Ollama model. Click a result’s timestamped
quote to play from its subtitle cue, or keep the surrounding clip.

### Benchmark local video import

```sh
.venv/bin/python tools/bench_import.py "/path/to/episode.mkv"
```

The benchmark starts Clipbench with a fresh temporary workspace and times upload,
library refresh, preview conversion when needed, and reading the served media metadata.
Use a typical source video for your workflow. FFprobe reads the preview over HTTP,
so the timing excludes browser rendering and optional background transcription and
suggestions. Use `--timeout SECONDS` for imports that need more than 10 minutes.

### Hardware video decoding

Clipbench decodes video on the CPU. On an M-series MacBook Air, the Mac's media engine
(VideoToolbox) read Clipbench's frames 2 to 8 times slower, at 480p and at 1080p, so it is off
by default. `CLIPBENCH_HWACCEL=1` turns it on for the scene and motion scans, the face, speaker,
layout and person analyses, and preview encodes, when FFmpeg has VideoToolbox (Homebrew's
`ffmpeg-full` does). Even then only formats the media engine decodes itself use it: 8-bit H.264
and 8- or 10-bit HEVC. A hardware decode that fails is redone on the CPU.
`.venv/bin/python tools/bench_decode.py "workspace/clips/<video>" --quick` times both on one of
your videos; leave out `--quick` to include the whole-video scan.

### Faster clip scoring (optional)

```sh
./setup.sh --rust
```

This builds `rust/clipbench_core`, a Rust copy of the clip scoring in `scripts/suggest.py`
(with `clip_hook`, `clip_moments`, `clip_beat` and `clip_profile`). It picks the same clips
with the same scores and reasons, 20 to 100 times faster: under a millisecond to rank a
23-minute episode once it is loaded. It needs a Rust compiler, which setup installs with
Homebrew when `cargo` is missing.

Without it, or with `CLIPBENCH_NO_RUST=1`, the Python scores as before. The Python stays the
reference: after changing the scoring, make the same change in
`rust/clipbench_core/src/score.rs`, rerun `./setup.sh --rust` and run
`tests/test_rust_scoring.py`, which fails when the two disagree. Until then the app uses the
Python on its own, because the Rust copy only runs while its `SUGGEST_VERSION` matches
`suggest.VERSION`. `rust/clipbench_core/bench.py` times both on a real video.

## Connect YouTube

1. In Google Cloud Console, enable the YouTube Data API v3 and create an OAuth client of type Desktop app.
2. Save the downloaded JSON as `workspace/data/youtube_client.json`.
3. Select a profile, open the connection icon at the top right, and choose Connect YouTube.

The app opens directly into your projects. Create profiles with the **+** in the sidebar;
each profile keeps its own projects and YouTube connection. Existing projects and the
previous connection belong to **Default**. Use the arrow on a project card to move it to
another profile. Project names remain unique across the app.

The watermark and title card take the channel's name and handle from this connection.

## Configuration

| Variable | Purpose | Default |
|---|---|---|
| `CLIPBENCH_WORKSPACE` | Where media, projects, Shorts and the database live | `./workspace` |
| `CLIPBENCH_DATA` | Database and account state only | `$CLIPBENCH_WORKSPACE/data` |
| `CLIPBENCH_LLM` | Ollama model used to rank suggestions | best installed model |
| `OLLAMA_HOST` | Ollama server | `http://127.0.0.1:11434` |
| `CLIPBENCH_LOG` | `debug` also logs every API request to `workspace/logs/clipbench.log` | `info` |

## Layout

```
scripts/      server, analysis and renderer (Python)
scripts/clipper_ui/  browser UI (no build step)
tests/        test suite
tools/        setup, relocation and packaging
docs/         how the pieces fit together
workspace/    your media and data, ignored by git
```

See [docs/how-it-works.md](docs/how-it-works.md) for the architecture and the path from a video to a published Short.

## Development

```sh
.venv/bin/python -m unittest discover -s tests
```

UI tests need Node.js (`brew install node`). Some tests render short synthetic media with FFmpeg.

## Packaging

```sh
python3 tools/starter_pack.py clipbench-starter.zip
```

Exports the committed application files only. No media, credentials or local data are included.
