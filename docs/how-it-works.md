# How Clipbench works

Clipbench runs a Python server on your Mac and opens the editor in your browser. FFmpeg handles media processing, Whisper transcribes audio, and an optional Ollama model ranks suggestions or searches for topics in dialogue.

For installation and everyday controls, see the [README](../README.md).

## From a video to a Short

| Step | What happens |
| --- | --- |
| **1. Import** | Add a local file, paste a link, or capture part of a live YouTube or Twitch stream. The source is associated with your project. |
| **2. Prepare** | Clipbench scans for scene cuts and motion, transcribes videos without English subtitles when a speech engine is available, and makes a playback proxy when needed. |
| **3. Find clips** | Get automatic suggestions or search dialogue with a prompt. Click a timestamped quote to preview the match, then keep the clips you want. |
| **4. Edit** | Arrange clips on the timeline and adjust framing, captions, transitions, and audio in the preview. |
| **5. Export or publish** | Render with FFmpeg to `workspace/shorts/`. With YouTube connected, upload as unlisted and manage visibility in YouTube Studio. |

## Architecture

| Component | Responsibility |
| --- | --- |
| [Server](../scripts/clipper.py) | Serves the editor and media, handles API requests, and coordinates background jobs. |
| [Browser UI](../scripts/clipper_ui/) | HTML, CSS, and JavaScript with no build step. |
| [Store](../scripts/store.py) | SQLite storage for projects, profiles, reviews, settings, and publishing history. |
| [Analysis](../scripts/video_scan.py) and [suggestions](../scripts/suggest.py) | Analyze the source and rank candidate clips. [Prompt search](../scripts/targeted_clips.py) works from the transcript. |
| [Renderer](../scripts/make_short.py) | Builds a video from the cut list, captions, layouts, and audio. |
| [Publisher](../scripts/publisher.py) | Connects to YouTube and manages uploads. |

Long-running jobs report status through the API so the editor can stay responsive while work continues.

## Workspace

| Path | Contents |
| --- | --- |
| `clips/` | Source videos, cached analysis and proxies in `.proxy/`, and cut files in `.cuts/`. |
| `broll/`, `audio/` | Additional footage and audio assets. |
| `projects/` | Exported cut lists. |
| `shorts/` | Rendered Shorts and their publishing assets. |
| `data/` | SQLite database, transcripts, previews, and OAuth client settings. |
| `logs/` | Server logs. |

`CLIPBENCH_WORKSPACE` changes the workspace location. `CLIPBENCH_DATA` changes the data directory independently. Git ignores the default workspace.

Profiles keep projects and YouTube connections separate. Publishing and channel branding use the account associated with the project’s stored profile.

## Development

Editor changes go through `state.project` and `changed()` for saving and undo. Run the suite with `.venv/bin/python -m unittest discover -s tests`. Browser-logic tests require Node.js.
