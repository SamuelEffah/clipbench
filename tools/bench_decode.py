"""Time Clipbench's video reads decoded on the CPU and on the Mac's media engine (VideoToolbox), on one of your videos.

    .venv/bin/python tools/bench_decode.py "workspace/clips/Some video.mp4" [start seconds] [length seconds]

Each read runs twice per way, and the faster run is kept. Set CLIPBENCH_NO_HWACCEL=1 to keep the app on the CPU
if the media engine turns out slower on your Mac.
"""
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import ffmpeg_env  # noqa: E402

ffmpeg_env.activate()
import clipper  # noqa: E402
import person_follow  # noqa: E402
import reframe  # noqa: E402
import video_scan  # noqa: E402


def best(run, tries=2):
    times = []
    for _ in range(tries):
        start = time.perf_counter()
        run()
        times.append(time.perf_counter() - start)
    return min(times)


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    src = sys.argv[1]
    start = float(sys.argv[2]) if len(sys.argv) > 2 else 0.0
    length = float(sys.argv[3]) if len(sys.argv) > 3 else 30.0
    if not ffmpeg_env.hw_decode({}):
        sys.exit("This FFmpeg has no VideoToolbox (or this is not a Mac), so there is nothing to compare.")
    reads = {
        "scene cuts + motion, whole video": lambda: video_scan.scan(src, clipper.SCENE_THRESHOLD, clipper.SCENE_MIN_GAP),
        f"face reframe frames, {length:.0f} s": lambda: list(reframe.read_frames(src, start, start + length)),
        f"speaker / layout frames, {length:.0f} s": lambda: list(person_follow.read_frames(src, start, start + length, 10, 640)),
        f"person follow frames, {length:.0f} s": lambda: list(person_follow.read_frames(src, start, start + length)),
    }
    print(f"{Path(src).name}\n{'read':42s} {'CPU':>8s} {'media engine':>13s}")
    for name, run in reads.items():
        os.environ[ffmpeg_env.NO_HWACCEL] = "1"
        cpu = best(run)
        os.environ.pop(ffmpeg_env.NO_HWACCEL)
        hw = best(run)
        print(f"{name:42s} {cpu:7.2f}s {hw:12.2f}s   {cpu / hw:4.1f}x")


if __name__ == "__main__":
    main()
