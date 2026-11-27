# Clipbench

A local video editor for finding, cutting, and publishing YouTube Shorts on your Mac.

- Import a video from a file, a link, or a live YouTube or Twitch stream.
- Find highlights automatically or search the dialogue with a prompt.
- Edit, caption, and reframe clips on a timeline with a vertical preview.
- Export 1080 × 1920 video or publish it to YouTube as unlisted.

## Quick start

Requires macOS and [Homebrew](https://brew.sh).

```sh
./setup.sh
./start.sh
```

Clipbench opens at [http://127.0.0.1:8765](http://127.0.0.1:8765). Your media and projects live in `workspace/` by default.

Run `./setup.sh --ai` to enable transcription, vocal separation, and person tracking. Install [Ollama](https://ollama.com) and a local model for AI-ranked suggestions and topic searches.

## Find clips

- Click **Find clips** for automatic suggestions.
- **Shift-click** or press **Shift+Enter** with the button focused to enter a prompt.
- Click a timestamped quote to play from the matching line. Use **Keep** and **Add kept** to add the surrounding clip.

Exact mentions use the transcript. Broader requests use Ollama.

## Connect YouTube

1. Enable the YouTube Data API v3 in Google Cloud Console and create a **Desktop app** OAuth client.
2. Save the client JSON as `workspace/data/youtube_client.json`.
3. Select a Clipbench profile and choose **Connect YouTube** from the connection menu.

Each profile has its own projects and YouTube connection.

## Configuration

Clipbench reads environment variables from the shell at launch. It does not load a `.env` file.

To choose an installed Ollama model for one launch, run:

```sh
CLIPBENCH_LLM=qwen2.5:3b ./start.sh
```

| Variable | Purpose | Default |
| --- | --- | --- |
| `CLIPBENCH_WORKSPACE` | Workspace directory | `workspace/` in the Clipbench folder |
| `CLIPBENCH_DATA` | Database and account settings directory | `$CLIPBENCH_WORKSPACE/data` |
| `CLIPBENCH_LLM` | Ollama model used for suggestions and topic searches | Automatically chosen from installed models |
| `OLLAMA_HOST` | Ollama server URL | `http://127.0.0.1:11434` |

## Development

```sh
.venv/bin/python -m unittest discover -s tests
```

UI tests require Node.js. See [How Clipbench works](docs/how-it-works.md) for the architecture and video workflow.
