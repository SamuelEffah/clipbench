#!/bin/bash
# Run from any directory; repeat safely without replacing local user data.
set -euo pipefail
cd "$(dirname "$0")"
if [[ "$(uname -s)" != Darwin ]]; then
  echo 'This starter currently supports macOS (the renderer uses macOS fonts).' >&2
  exit 1
fi
ai=false
rust=false
for arg in "$@"; do
  case "$arg" in
    --ai) ai=true ;;
    --rust) rust=true ;;
    *) echo 'Usage: ./setup.sh [--ai] [--rust]' >&2; exit 2 ;;
  esac
done
if ! command -v brew >/dev/null; then
  echo 'Install Homebrew from https://brew.sh, then rerun ./setup.sh.' >&2
  exit 1
fi
# ffmpeg-full, not ffmpeg: the plain formula no longer has the drawtext and subtitles filters.
brew install python@3.11 ffmpeg-full
# The bottle Homebrew just poured is not always usable on this exact macOS build, so take
# the first interpreter that actually works rather than the one that was just installed.
PYTHON="$(tools/pick_python.sh \
  "$(brew --prefix python@3.11)/bin/python3.11" \
  "$(brew --prefix)/bin/python3.12" "$(brew --prefix)/bin/python3.13" \
  "$(brew --prefix)/bin/python3.14" python3)"
echo "Using $PYTHON"
if [[ -e .venv ]] && ! .venv/bin/python -m pip --version >/dev/null 2>&1; then
  echo 'Replacing the incomplete .venv left by an earlier attempt.'
  rm -rf .venv
fi
"$PYTHON" -m venv .venv
.venv/bin/python -m pip install --upgrade pip
requirements=requirements.txt
if $ai; then requirements=requirements-ai.txt; fi
.venv/bin/python -m pip install -r "$requirements"
export PATH="$PWD/.venv/bin:$PATH"
.venv/bin/python tools/relocate.py
.venv/bin/python tools/workspace.py
if $ai; then .venv/bin/python tools/setup_models.py; fi
if $rust; then
  # Clip scoring compiled from Rust: same clips and scores as the Python, 20-100x faster. Optional.
  command -v cargo >/dev/null || brew install rust
  .venv/bin/python -m pip install ./rust/clipbench_core
fi
.venv/bin/python tools/check_setup.py
echo 'Ready. Start with ./start.sh'
