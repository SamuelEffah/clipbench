"""Time Clipbench's video reads decoded on the CPU and on the Mac's media engine (VideoToolbox), on one of your videos.

    .venv/bin/python tools/bench_decode.py "workspace/clips/Some video.mp4" [start seconds] [length seconds] [--quick]

--quick skips the whole-video scan, which on a long video takes minutes.

Each read runs twice per way, and the faster run is kept. Clipbench decodes on the CPU unless CLIPBENCH_HWACCEL=1
is set; set it only if the media engine comes out faster on your Mac.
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
    flags = {a for a in sys.argv[1:] if a.startswith("--")}
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if not args:
        sys.exit(__doc__)
    src = args[0]
    start = float(args[1]) if len(args) > 1 else 0.0
    length = float(args[2]) if len(args) > 2 else 30.0
    if not ffmpeg_env.hw_decode({ffmpeg_env.HWACCEL: "1"}):
        sys.exit("This FFmpeg has no VideoToolbox (or this is not a Mac), so there is nothing to compare.")
    reads = {
        "scene cuts + motion, whole video": lambda: video_scan.scan(src, clipper.SCENE_THRESHOLD, clipper.SCENE_MIN_GAP),
        f"face reframe frames, {length:.0f} s": lambda: list(reframe.read_frames(src, start, start + length)),
        f"speaker / layout frames, {length:.0f} s": lambda: list(person_follow.read_frames(src, start, start + length, 10, 640)),
        f"person follow frames, {length:.0f} s": lambda: list(person_follow.read_frames(src, start, start + length)),
    }
    if "--quick" in flags:
        reads.pop(next(iter(reads)))
    fmt = ffmpeg_env.video_format(src)
    chosen = ("the media engine" if ffmpeg_env.hw_suits(src) else "the CPU, as the media engine cannot decode it") \
        if os.environ.get(ffmpeg_env.HWACCEL) else f"the CPU (set {ffmpeg_env.HWACCEL}=1 for the media engine)"
    print(f"{Path(src).name}\nformat: {' '.join(fmt) if fmt else 'unknown'}; Clipbench decodes it on {chosen}")
    print(f"{'read':42s} {'CPU':>8s} {'media engine':>13s}")
    suits = ffmpeg_env.hw_suits
    ffmpeg_env.hw_suits = lambda _src: True  # time the media engine even on formats Clipbench keeps off it
    for name, run in reads.items():
        was = os.environ.pop(ffmpeg_env.HWACCEL, None)
        cpu = best(run)
        os.environ[ffmpeg_env.HWACCEL] = "1"
        hw = best(run)
        os.environ.pop(ffmpeg_env.HWACCEL)
        if was is not None:
            os.environ[ffmpeg_env.HWACCEL] = was
        print(f"{name:42s} {cpu:7.2f}s {hw:12.2f}s   {cpu / hw:4.1f}x")
    ffmpeg_env.hw_suits = suits


if __name__ == "__main__":
    main()
