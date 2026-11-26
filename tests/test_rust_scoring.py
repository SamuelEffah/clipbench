"""The Rust scorer (rust/clipbench_core) must pick the same clips, with the same scores, reasons and parts, as the
Python in suggest.py, which stays the reference. Skipped when the module is not built (./setup.sh --rust)."""
import os
import random
import unittest
from unittest import mock

from tests.test_suggest import suggest
import clip_profile

ALL_PROFILES = [{"kind": k, "steady": s} for k in ("speech", "visual", "audio", "mixed") for s in (False, True)]
WORDS = ("and so but what why you I don't no stop wait well that's because hello there look never the a it was "
         "really okay maybe café 12").split()


def python_only():
    return mock.patch.dict(os.environ, {"CLIPBENCH_NO_RUST": "1"})


def text(rng):
    words = []
    for _ in range(rng.randrange(0, 16)):
        w = rng.choice(WORDS)
        if rng.random() < 0.25:
            w += rng.choice([".", "!", "?", "…", "?!", '."', ","])
        words.append(w)
    return " ".join(words)


def video(rng):
    per_sec = 20
    duration = rng.choice([rng.uniform(5, 60), rng.uniform(60, 600)])
    n = int(duration * per_sec)
    if rng.random() < 0.5:
        peaks = [rng.randrange(256) for _ in range(n)]
    else:
        peaks, level = [], 0
        for _ in range(n):
            if rng.random() < 0.02:
                level = rng.choice([0, 10, 80, 200, 255])
            peaks.append(max(0, min(255, level + rng.randrange(-20, 21))))
    cues, t = [], rng.uniform(0, 5)
    while t < duration and rng.random() > 0.01:
        a = round(t, 3)
        b = round(a + rng.uniform(0.3, 6), 3)
        cues.append((a, b, text(rng)))
        t = b + rng.choice([0, 0.2, 1, 2.4, 3, 7, 12])
    scenes = sorted(round(rng.uniform(0, duration), 2) for _ in range(rng.randrange(0, 60)))
    motion = None if rng.random() < 0.3 else {"per_sec": 4, "values": [rng.randrange(256) for _ in range(int(duration * 4))]}
    return cues, duration, scenes, peaks, per_sec, motion


@unittest.skipIf(suggest.clipbench_core is None, "Rust scorer not built (./setup.sh --rust)")
class RustMatchesPython(unittest.TestCase):
    def setUp(self):
        patch = mock.patch.dict(os.environ)
        patch.start()
        os.environ.pop("CLIPBENCH_NO_RUST", None)
        self.addCleanup(patch.stop)

    def both(self, *args, **kw):
        fast = suggest.suggest(*args, **kw)
        with python_only():
            slow = suggest.suggest(*args, **kw)
        return fast, slow

    def test_rust_is_used_when_built(self):
        cues, duration, scenes, peaks, per_sec, motion = video(random.Random(1))
        self.assertIsNotNone(suggest.fast_video(cues, duration, scenes, peaks, per_sec, motion))
        with python_only():
            self.assertIsNone(suggest.fast_video(cues, duration, scenes, peaks, per_sec, motion))
        with python_only(), mock.patch.object(suggest.clipbench_core, "Video") as made:
            suggest.suggest(cues, duration, scenes, peaks, per_sec)
        made.assert_not_called()

    def test_same_clips_on_random_videos(self):
        rng = random.Random(2026)
        for case in range(120):
            cues, duration, scenes, peaks, per_sec, motion = video(rng)
            profile = rng.choice(ALL_PROFILES + [None])
            with self.subTest(case=case, profile=profile):
                fast, slow = self.both(cues, duration, scenes, peaks, per_sec, profile=profile, motion=motion)
                self.assertEqual(fast, slow)

    def test_same_profile(self):
        rng = random.Random(7)
        for _ in range(40):
            cues, duration, scenes, peaks, per_sec, motion = video(rng)
            fast = suggest.fast_video(cues, duration, scenes, peaks, per_sec, motion)
            self.assertEqual(fast.profile(), clip_profile.profile(cues, duration, scenes, peaks, per_sec))

    def test_same_items_for_the_model(self):
        rng = random.Random(11)
        for _ in range(40):
            cues, duration, scenes, peaks, per_sec, motion = video(rng)
            profile = rng.choice(ALL_PROFILES)
            fast = suggest.fast_video(cues, duration, scenes, peaks, per_sec, motion)
            self.assertEqual(fast.items(profile), suggest.scored(cues, duration, scenes, peaks, per_sec, profile, motion))

    def test_same_ranking_with_a_model(self):
        rng = random.Random(5)
        for _ in range(15):
            cues, duration, scenes, peaks, per_sec, motion = video(rng)
            def ask(model, batch):
                return {1: (len(batch[0]["text"]) % 11 / 10, "joke")}
            seen = {True: [], False: []}
            with mock.patch.object(suggest, "ask", side_effect=ask):
                fast = suggest.suggest(cues, duration, scenes, peaks, per_sec, model="m", motion=motion,
                                       partial=seen[True].append)
                with python_only():
                    slow = suggest.suggest(cues, duration, scenes, peaks, per_sec, model="m", motion=motion,
                                           partial=seen[False].append)
            self.assertEqual(fast, slow)
            self.assertEqual(seen[True], seen[False])

    def test_a_rust_copy_of_older_scoring_is_not_used(self):
        cues, duration, scenes, peaks, per_sec, motion = video(random.Random(4))
        with mock.patch.object(suggest, "VERSION", suggest.VERSION + 1):
            self.assertIsNone(suggest.fast_video(cues, duration, scenes, peaks, per_sec, motion))

    def test_inputs_it_cannot_read_fall_back_to_python(self):
        cues, duration, scenes, peaks, per_sec, motion = video(random.Random(3))
        halves = [p + 0.5 for p in peaks]
        self.assertIsNone(suggest.fast_video(cues, duration, scenes, halves, per_sec, motion))
        with python_only():
            expected = suggest.suggest(cues, duration, scenes, halves, per_sec, motion=motion)
        self.assertEqual(suggest.suggest(cues, duration, scenes, halves, per_sec, motion=motion), expected)

    def test_tuples_lists_and_loud_peaks(self):
        cues = [(10.0, 13.0, "What are you doing?!"), (13.2, 16.0, "Stop. Right now!"), (16.2, 19.0, "I can't believe this.")]
        for given in (cues, [list(c) for c in cues]):
            for peaks in ([300] * 2000, [200] * 2000):
                fast, slow = self.both(given, 100, [9.6], peaks, 20)
                self.assertEqual(fast, slow)


if __name__ == "__main__":
    unittest.main()
