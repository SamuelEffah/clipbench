"""Find an FFmpeg that can draw text and burn captions.

The renderer uses the drawtext and subtitles filters, which need freetype and libass.
Homebrew's plain `ffmpeg` formula no longer builds with either; `ffmpeg-full` does, but
it is keg-only, so Homebrew never links it into PATH. The server and the renderer put an
installed ffmpeg-full first themselves, so it works however the app was started.
"""
import json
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


HWACCEL = "CLIPBENCH_HWACCEL"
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
    """Options to put before `-i` so FFmpeg decodes video on the Mac's media engine (VideoToolbox). Only with
    CLIPBENCH_HWACCEL=1 set, on a Mac whose FFmpeg has VideoToolbox: on an M-series MacBook Air the media engine read
    Clipbench's frames 2 to 8 times slower than the CPU, at 480p and at 1080p, so the CPU is the default."""
    if not environ.get(HWACCEL) or platform != "darwin":
        return []
    return ["-hwaccel", "videotoolbox"] if "videotoolbox" in listed_hwaccels() else []


# What Apple's media engine decodes: 8-bit 4:2:0 H.264 and 8- or 10-bit 4:2:0 HEVC. On anything else, 10-bit H.264
# above all, FFmpeg would try the hardware and fall back to the CPU, which costs time for nothing.
HW_FORMATS = {("h264", "yuv420p"), ("h264", "yuvj420p"), ("hevc", "yuv420p"), ("hevc", "yuvj420p"), ("hevc", "yuv420p10le")}
_formats = {}


def video_format(src):
    """(codec, pixel format) of the file's first video stream, asked once per version of the file. None when unreadable."""
    try:
        st = os.stat(src)
    except (OSError, TypeError, ValueError):
        return None
    key = (str(src), st.st_mtime_ns, st.st_size)
    if key not in _formats:
        if len(_formats) > 256:
            _formats.clear()
        try:
            out = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                                  "stream=codec_name,pix_fmt", "-of", "json", str(src)],
                                 capture_output=True, text=True, timeout=30).stdout
            stream = (json.loads(out or "{}").get("streams") or [{}])[0]
            _formats[key] = (stream.get("codec_name"), stream.get("pix_fmt")) if stream.get("codec_name") else None
        except (OSError, subprocess.SubprocessError, ValueError):
            _formats[key] = None
    return _formats[key]


def hw_suits(src):
    """Whether the media engine can decode this file itself, rather than FFmpeg falling back to the CPU frame by frame."""
    return video_format(src) in HW_FORMATS


def decode_attempts(src):
    """Decode options to try in turn for this file: the hardware first when there is one and it can decode the file,
    then the CPU, in case the hardware fails partway on a file FFmpeg could not tell it would fail on."""
    hw = hw_decode()
    return [hw, []] if hw and hw_suits(src) else [[]]


def missing_filters(filters_output):
    """Which of the filters the renderer needs are absent from `ffmpeg -filters` output."""
    names = {line.split()[1] for line in filters_output.splitlines() if len(line.split()) > 1}
    return [name for name in NEEDED_FILTERS if name not in names]
