"""Video is decoded on the Mac's media engine when FFmpeg has VideoToolbox, and on the CPU when it does not, when it is
switched off, or when the hardware decode fails. Either way every reader gets the same frames."""
import io
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import clip_motion  # noqa: E402
import clipper  # noqa: E402
import ffmpeg_env  # noqa: E402
import person_follow  # noqa: E402
import reframe  # noqa: E402
import video_scan  # noqa: E402

BROKEN = ["-hwaccel", "no_such_engine"]  # FFmpeg refuses this at once, as a failing hardware decode would


def make(tmp):
    path = Path(tmp) / "v.mp4"
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "color=c=gray:size=320x180:rate=25:d=2",
                    "-f", "lavfi", "-i", "testsrc=size=320x180:rate=25:d=2",
                    "-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0", "-pix_fmt", "yuv420p", str(path)], check=True)
    return str(path)


class Choosing(unittest.TestCase):
    def test_videotoolbox_on_a_mac_whose_ffmpeg_has_it(self):
        with mock.patch.object(ffmpeg_env, "listed_hwaccels", return_value={"videotoolbox"}):
            on = {"CLIPBENCH_HWACCEL": "1"}
            self.assertEqual(ffmpeg_env.hw_decode(on, "darwin"), ["-hwaccel", "videotoolbox"])
            self.assertEqual(ffmpeg_env.hw_decode(on, "linux"), [])
            self.assertEqual(ffmpeg_env.hw_decode({}, "darwin"), [])  # off unless asked for: the CPU was faster
        with mock.patch.object(ffmpeg_env, "listed_hwaccels", return_value={"vulkan"}):
            self.assertEqual(ffmpeg_env.hw_decode({"CLIPBENCH_HWACCEL": "1"}, "darwin"), [])

    def test_the_cpu_is_always_the_last_try(self):
        with mock.patch.object(ffmpeg_env, "hw_decode", return_value=["-hwaccel", "videotoolbox"]), \
             mock.patch.object(ffmpeg_env, "hw_suits", return_value=True):
            self.assertEqual(ffmpeg_env.decode_attempts("v.mp4"), [["-hwaccel", "videotoolbox"], []])
        with mock.patch.object(ffmpeg_env, "hw_decode", return_value=[]):
            self.assertEqual(ffmpeg_env.decode_attempts("v.mp4"), [[]])

    def test_only_formats_the_media_engine_decodes_itself(self):
        cases = {("h264", "yuv420p"): True, ("hevc", "yuv420p10le"): True,
                 ("h264", "yuv420p10le"): False,  # 10-bit H.264: the media engine cannot decode it
                 ("h264", "yuv444p"): False, ("vp9", "yuv420p"): False, None: False}
        for fmt, suits in cases.items():
            with mock.patch.object(ffmpeg_env, "hw_decode", return_value=["-hwaccel", "videotoolbox"]), \
                 mock.patch.object(ffmpeg_env, "video_format", return_value=fmt):
                self.assertEqual(ffmpeg_env.decode_attempts("v.mkv")[0] == ["-hwaccel", "videotoolbox"], suits, fmt)

    def test_reads_the_format_of_a_real_file_once(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = make(tmp)
            with mock.patch.dict(ffmpeg_env._formats, clear=True), \
                 mock.patch.object(ffmpeg_env.subprocess, "run", wraps=subprocess.run) as run:
                self.assertEqual(ffmpeg_env.video_format(src), ("h264", "yuv420p"))
                self.assertEqual(ffmpeg_env.video_format(src), ("h264", "yuv420p"))
            self.assertEqual(run.call_count, 1)
        self.assertIsNone(ffmpeg_env.video_format(str(Path(tmp) / "gone.mp4")))

    def test_reads_the_list_ffmpeg_prints_once(self):
        listing = "Hardware acceleration methods:\nvideotoolbox\n\n"
        with mock.patch.dict(ffmpeg_env._hwaccels, clear=True), \
             mock.patch.object(ffmpeg_env.subprocess, "run", return_value=mock.Mock(stdout=listing)) as run:
            self.assertEqual(ffmpeg_env.listed_hwaccels(), {"videotoolbox"})
            self.assertEqual(ffmpeg_env.listed_hwaccels(), {"videotoolbox"})
        run.assert_called_once()

    def test_an_ffmpeg_that_cannot_be_asked_has_none(self):
        with mock.patch.dict(ffmpeg_env._hwaccels, clear=True), \
             mock.patch.object(ffmpeg_env.subprocess, "run", side_effect=OSError("missing")):
            self.assertEqual(ffmpeg_env.listed_hwaccels(), set())


class FallingBack(unittest.TestCase):
    """A hardware decode that fails is redone on the CPU, and the answer is what the CPU alone gives."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.src = make(self.tmp.name)

    def both(self, read):
        with mock.patch.object(ffmpeg_env, "hw_decode", return_value=[]):
            plain = read()
        with mock.patch.object(ffmpeg_env, "hw_decode", return_value=BROKEN):
            rescued = read()
        return plain, rescued

    def test_scene_and_motion_scan(self):
        plain, rescued = self.both(lambda: video_scan.scan(self.src, clipper.SCENE_THRESHOLD, clipper.SCENE_MIN_GAP))
        if plain == (None, None):
            self.skipTest("this FFmpeg cannot run the one-decode scan (it needs -fps_mode, FFmpeg 5.1 or newer)")
        self.assertTrue(plain[0])
        self.assertEqual(rescued, plain)

    def test_motion_and_scene_cuts_on_their_own(self):
        self.assertEqual(*self.both(lambda: clip_motion.compute(self.src)))
        plain, rescued = self.both(lambda: clipper.detect_scenes(self.src))
        self.assertTrue(plain)
        self.assertEqual(rescued, plain)

    def test_frames_for_faces_and_people(self):
        def gray():
            return [(t, f.tobytes()) for t, f in reframe.read_frames(self.src, 0.5, 3.5, step=0.5)]

        def colour():
            return [(t, f.tobytes()) for t, f in person_follow.read_frames(self.src, 0.5, 3.5, fps=4, width=160)]
        for read in (gray, colour):
            plain, rescued = self.both(read)
            self.assertTrue(plain)
            self.assertEqual(rescued, plain)

    def test_a_read_stopped_early_starts_no_second_decode(self):
        with mock.patch.object(ffmpeg_env, "hw_decode", return_value=[]), \
             mock.patch.object(reframe.subprocess, "Popen", wraps=subprocess.Popen) as launched:
            frames = reframe.read_frames(self.src, 0.5, 3.5, step=0.5)
            next(frames)
            frames.close()
        decodes = [c for c in launched.call_args_list if c.args[0][0] == "ffmpeg"]
        self.assertEqual(len(decodes), 1)


class PreviewEncode(unittest.TestCase):
    def test_tries_the_media_engine_then_the_cpu(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, vid, commands, codes = Path(tmp), "f" * 12, [], iter([1, 0])

            def launch(cmd, **kwargs):
                commands.append(cmd)
                Path(cmd[-1]).write_bytes(b"preview")
                return mock.Mock(stdout=io.StringIO("out_time_ms=1000000\n"), wait=mock.Mock(return_value=next(codes)))
            self.addCleanup(clipper.proxies.pop, vid, None)
            with mock.patch.object(clipper, "PROXY_DIR", root), \
                 mock.patch.object(clipper, "probe", return_value={"duration": 2, "video": "vp9", "audio": "opus"}), \
                 mock.patch.object(ffmpeg_env, "hw_decode", return_value=["-hwaccel", "videotoolbox"]), \
                 mock.patch.object(ffmpeg_env, "hw_suits", return_value=True), \
                 mock.patch.object(clipper.subprocess, "Popen", side_effect=launch):
                clipper.run_proxy(vid, root / "source.mkv")
            self.assertEqual(clipper.proxies[vid]["state"], "ready")
        first, second = commands
        self.assertEqual(first[first.index("-i") - 2:first.index("-i")], ["-hwaccel", "videotoolbox"])
        self.assertNotIn("-hwaccel", second)
        self.assertIn("libx264", first)
        self.assertIn("libx264", second)

    def test_a_stream_copy_decodes_nothing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, vid, commands = Path(tmp), "c" * 12, []

            def launch(cmd, **kwargs):
                commands.append(cmd)
                Path(cmd[-1]).write_bytes(b"preview")
                return mock.Mock(stdout=io.StringIO(""), wait=mock.Mock(return_value=0))
            self.addCleanup(clipper.proxies.pop, vid, None)
            with mock.patch.object(clipper, "PROXY_DIR", root), \
                 mock.patch.object(clipper, "probe", return_value={"duration": 2, "video": "h264", "audio": "aac",
                                                                   "pixel_format": "yuv420p"}), \
                 mock.patch.object(ffmpeg_env, "hw_decode", return_value=["-hwaccel", "videotoolbox"]), \
                 mock.patch.object(clipper.subprocess, "Popen", side_effect=launch):
                clipper.run_proxy(vid, root / "source.mkv")
        self.assertEqual(len(commands), 1)
        self.assertNotIn("-hwaccel", commands[0])


if __name__ == "__main__":
    unittest.main()
