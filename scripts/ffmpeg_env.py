"""Find an FFmpeg that can draw text and burn captions.

The renderer uses the drawtext and subtitles filters, which need freetype and libass.
Homebrew's plain `ffmpeg` formula no longer builds with either; `ffmpeg-full` does, but
it is keg-only, so Homebrew never links it into PATH. The server and the renderer put an
installed ffmpeg-full first themselves, so it works however the app was started.
"""
import os
import shutil
import subprocess
import sys
from pathlib import Path

FULL_BUILDS = (Path("/opt/homebrew/opt/ffmpeg-full/bin"), Path("/usr/local/opt/ffmpeg-full/bin"))
NEEDED_FILTERS = ("drawtext", "subtitles")


def prefer_full_ffmpeg(environ=os.environ, builds=FULL_BUILDS):
    """The PATH value with an installed ffmpeg-full in front; the environment given is not changed."""
    path = environ.get("PATH", "")
    folders = path.split(os.pathsep) if path else []
    for folder in builds:
        if (folder / "ffmpeg").is_file():
            return path if str(folder) in folders else os.pathsep.join([str(folder), *folders])
    return path


def activate(environ=os.environ):
    """Apply prefer_full_ffmpeg to this process, and so to every FFmpeg it starts."""
    environ["PATH"] = prefer_full_ffmpeg(environ)


NO_HWACCEL = "CLIPBENCH_NO_HWACCEL"
_hwaccels = {}


def listed_hwaccels(ffmpeg="ffmpeg"):
    """The hardware decoders this FFmpeg was built with (`ffmpeg -hwaccels`), asked once per FFmpeg found on PATH."""
    key = shutil.which(ffmpeg)
    if key not in _hwaccels:
        try:
            out = subprocess.run([ffmpeg, "-hide_banner", "-hwaccels"], capture_output=True, text=True, timeout=10).stdout
            _hwaccels[key] = set(out.split("\n")[1:]) - {""}
        except (OSError, subprocess.SubprocessError):
            _hwaccels[key] = set()
    return _hwaccels[key]


def hw_decode(environ=os.environ, platform=sys.platform):
    """Options to put before `-i` so FFmpeg decodes video on the Mac's media engine (VideoToolbox) and leaves the CPU
    to the detectors. FFmpeg still decodes on the CPU any stream the hardware cannot, such as 10-bit H.264. Empty off
    macOS, when this FFmpeg has no VideoToolbox, or with CLIPBENCH_NO_HWACCEL set."""
    if environ.get(NO_HWACCEL) or platform != "darwin":
        return []
    return ["-hwaccel", "videotoolbox"] if "videotoolbox" in listed_hwaccels() else []


def decode_attempts():
    """Decode options to try in turn: the hardware first when there is one, then the CPU, in case the hardware fails
    partway on a file FFmpeg could not tell it would fail on."""
    hw = hw_decode()
    return [hw, []] if hw else [[]]


def missing_filters(filters_output):
    """Which of the filters the renderer needs are absent from `ffmpeg -filters` output."""
    names = {line.split()[1] for line in filters_output.splitlines() if len(line.split()) > 1}
    return [name for name in NEEDED_FILTERS if name not in names]
