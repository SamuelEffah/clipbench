import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import targeted_clips


class TargetedClipsTests(unittest.TestCase):
    def test_dialogue_windows_do_not_join_distant_lines(self):
        cues = [(1, 3, "LeBron James scores."), (13, 15, "The dog steals the ball.")]
        windows = list(targeted_clips.dialogue_windows(cues, 20))
        self.assertEqual([window["text"] for window in windows], [cue[2] for cue in cues])
        self.assertLessEqual(windows[0]["out"], windows[1]["in"])

    def test_dialogue_requires_a_quote_from_the_returned_interval(self):
        clips = [{"n": 1, "text": "LeBron James scores."}, {"n": 2, "text": "The dog steals the ball."}]
        rows = [{"n": 2, "evidence": "LeBron James scores"}, {"n": 1, "evidence": "LeBron James scores"}]
        response = {"message": {"content": json.dumps({"matches": rows})}}
        with patch.object(targeted_clips, "ollama", return_value=response):
            self.assertEqual(targeted_clips.matches("local", "Find LeBron James", clips), [
                {**clips[0], "why": "LeBron James scores"},
            ])


    def test_recognizes_literal_mentions_and_leaves_topics_for_the_model(self):
        for prompt in ('Find clips where LeBron James is mentioned', 'Find mentions of "LeBron James"',
                       'Find clips containing "LeBron James"'):
            self.assertEqual(targeted_clips.exact_phrase(prompt), "LeBron James")
        self.assertIsNone(targeted_clips.exact_phrase("Find commentary explaining why the defense broke down"))

    def test_exact_quote_spans_nearby_cues_and_uses_matching_start_time(self):
        cues = [(10, 11, "A pass to LeBron"), (11.5, 13, "James at the rim."),
                (20, 22, "Jameson and LeBronson. LeBron"), (25, 27, "James runs.")]
        self.assertEqual(targeted_clips.exact_matches(12.8, cues, "LeBron James"), [{
            "in": 8, "out": 12.8, "at": 10, "text": "LeBron James",
            "why": "LeBron James", "match_kind": "exact",
        }])
        self.assertEqual(list(targeted_clips.quote_hits(cues, "Bron")), [])
        self.assertEqual(len(list(targeted_clips.quote_hits(cues, "LeBron James"))), 1)

    def test_related_match_starts_at_evidence_and_has_short_context(self):
        cues = [(1, 4, "The game starts."), (6, 8, "The help defender got there late.")]
        response = {"message": {"content": '{"matches":[{"n":1,"evidence":"help defender got there late"}]}'}}
        with patch.object(targeted_clips, "ollama", return_value=response):
            clips = targeted_clips.find(30, cues, "Find why the defense broke down", "local", lambda *_: None)
        self.assertEqual(clips, [{
            "in": 4, "out": 11, "at": 6, "text": "help defender got there late",
            "why": "help defender got there late", "match_kind": "related",
        }])

    def test_close_spelling_comes_from_the_transcript(self):
        cues = [(1, 3, "LeBron James scores."), (13, 15, "A dog steals the ball.")]
        self.assertEqual(targeted_clips.close_spellings(cues, "Lebron Jams"), ["LeBron James"])
        self.assertEqual(targeted_clips.close_spellings(cues, "Michael Jordan"), [])
