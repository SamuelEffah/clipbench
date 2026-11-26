"""Time clip scoring in Python and in Rust on the same video, and check they agree.

    .venv/bin/python rust/clipbench_core/bench.py --save "workspace/clips/Some video.mkv" video.json
    .venv/bin/python rust/clipbench_core/bench.py video.json [more.json ...]

--save decodes the video once (sound, scene cuts, motion) and keeps what scoring reads, so the timing runs
need no FFmpeg. A video without subtitles or a transcript has nothing to save.
"""
import json
import os
import statistics
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))


def save(video, out):
    import clip_motion
    import clipper
    src = Path(video).resolve()
    cues = clipper.dialogue_cues(src)
    if not cues:
        sys.exit("No subtitles or transcript for this video yet: let Clipbench listen to it first.")
    wave = clipper.compute_wave(src)
    data = {"cues": cues, "dur": clipper.probe(src)["duration"], "scenes": clipper.detect_scenes(src) or [],
            "peaks": wave["peaks"], "per_sec": wave["per_sec"], "motion": clip_motion.compute(src)}
    Path(out).write_text(json.dumps(data))
    print(f"saved {out}: {len(cues)} lines, {len(data['scenes'])} cuts, {len(wave['peaks'])} peaks")


def median_ms(fn, runs):
    fn()
    times = []
    for _ in range(runs):
        start = time.perf_counter()
        fn()
        times.append(time.perf_counter() - start)
    return statistics.median(times) * 1000


def bench(path):
    import clip_profile
    import suggest
    if suggest.clipbench_core is None:
        sys.exit("The Rust scorer is not installed: run ./setup.sh --rust")
    d = json.loads(Path(path).read_text())
    cues, dur, scenes, peaks, ps, motion = d["cues"], d["dur"], d["scenes"], d["peaks"], d["per_sec"], d["motion"]
    for label, said in (("with dialogue", cues), ("sound and picture only", [])):
        profile = clip_profile.profile(said, dur, scenes, peaks, ps)
        os.environ["CLIPBENCH_NO_RUST"] = "1"
        expected = suggest.suggest(said, dur, scenes, peaks, ps, profile=profile, motion=motion)
        os.environ.pop("CLIPBENCH_NO_RUST")
        video = suggest.fast_video(said, dur, scenes, peaks, ps, motion)
        same = video.suggest(profile) == expected and video.profile() == profile
        py_profile = median_ms(lambda: clip_profile.profile(said, dur, scenes, peaks, ps), 20)
        os.environ["CLIPBENCH_NO_RUST"] = "1"
        py_suggest = median_ms(lambda: suggest.suggest(said, dur, scenes, peaks, ps, profile=profile, motion=motion), 10)
        os.environ.pop("CLIPBENCH_NO_RUST")
        rows = [
            ("Python: profile + suggest", py_profile + py_suggest),
            ("Rust: load the video", median_ms(lambda: suggest.fast_video(said, dur, scenes, peaks, ps, motion), 300)),
            ("Rust: profile", median_ms(video.profile, 300)),
            ("Rust: suggest (video loaded)", median_ms(lambda: video.suggest(profile), 1000)),
            ("Rust: load + profile + suggest", median_ms(lambda: suggest.fast_video(said, dur, scenes, peaks, ps, motion).suggest(), 300)),
        ]
        print(f"\n{Path(path).name}, {label} ({profile['kind']}, {len(said)} lines) - "
              f"{'same clips and scores' if same else 'RESULTS DIFFER'}")
        for name, ms in rows:
            print(f"  {name:34s} {ms:8.3f} ms")


if __name__ == "__main__":
    args = sys.argv[1:]
    if len(args) == 3 and args[0] == "--save":
        save(args[1], args[2])
    elif args and "--save" not in args:
        for p in args:
            bench(p)
    else:
        sys.exit(__doc__)
