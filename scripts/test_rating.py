#!/usr/bin/env python3
"""Tests of scripts/rating.py, with a few games written by hand: scripts/test_rating.py"""
import contextlib
import io
import tempfile
import unittest
from pathlib import Path

import rating


def game(white, black, result, comment, termination=None):
    tag = f'[Termination "{termination}"]\n' if termination else ""
    return (
        f'[Event "Test"]\n[White "{white}"]\n[Black "{black}"]\n[Result "{result}"]\n{tag}\n'
        f"1. e4 {{book}} e5 {{+0.31/20 1.5s}} 2. Nf3 {{+0.25/21 2.0s, {comment}}} {result}\n\n"
    )


US, THEM = "Stormefish-v4.5-4c84437", "carp-3.0.1"
GAMES = (
    game(US, THEM, "1-0", "White mates")
    + game(THEM, US, "1-0", "Black loses on time", "time forfeit")
    + game(US, THEM, "1/2-1/2", "Draw by 3-fold repetition")
    + game(THEM, US, "0-1", "White makes an illegal move: e2e5", "illegal move")
    + game(US, THEM, "0-1", "White disconnects", "abandoned")
    + game(THEM, US, "0-1", "something new", "something new")
    + game(US, THEM, "*", "No result", "unterminated")
)


class Rating(unittest.TestCase):
    def test_reads_pgn(self):
        score, (ours, theirs) = rating.read_pgn(GAMES)
        self.assertEqual(score, [3, 1, 2])
        self.assertEqual(ours, {"On time": 1, "Crash": 1})
        self.assertEqual(theirs, {"Illegal move": 1, "Other": 1})
        with self.assertRaises(SystemExit):
            rating.read_pgn(game("a", "b", "1-0", "White mates"))

    def test_estimates(self):
        self.assertIsNone(rating.estimate([(3500, 10, 5, 0, 0)]))
        # An even score against one opponent: its rating, and its margin in full.
        value, luck, both = rating.estimate([(3500, 10, 10, 20, 10)])
        self.assertAlmostEqual(value, 3500, places=3)
        self.assertAlmostEqual(both**2, luck**2 + 10**2, places=3)
        # Two opponents at the same distance count the same, so their errors partly cancel.
        value, luck, both = rating.estimate([(3400, 10, 20, 20, 10), (3600, 10, 10, 20, 20)])
        self.assertAlmostEqual(value, 3500, delta=1)
        self.assertAlmostEqual(both**2 - luck**2, 10**2 / 2, places=1)

    def test_reports_missing_games(self):
        opponents = ["# comment", "carp-3.0.1 3525 8 sum url", "akimbo-1.0.0 3569 9 sum url"]
        for suffix, text in [("pgn", GAMES), ("txt", "3 1 2 0 1 1 1 0 1 2\n")]:
            with tempfile.TemporaryDirectory() as folder:
                Path(folder, f"carp-3.0.1.1.{suffix}").write_text(text)
                output = io.StringIO()
                with contextlib.redirect_stdout(output):
                    rating.report(Path(folder), opponents, 2, 6)
            output = output.getvalue()
            self.assertIn("| carp-3.0.1 | 3525 ± 8 | 3 | 1 | 2 | 58.3% |", output)
            self.assertIn("| akimbo-1.0.0 | 3569 ± 9 | 0 | 0 | 0 | | no games |", output)
            self.assertNotIn("carp-3.0.1, part 1", output)
            self.assertIn("- carp-3.0.1, part 2: 0 of 6 games", output)
            self.assertIn("- akimbo-1.0.0, part 1: 0 of 6 games", output)
            self.assertIn("| Stormefish | 1 | 0 | 1 | 0 |" if suffix == "pgn" else "| Stormefish | 1 |\n", output)


if __name__ == "__main__":
    unittest.main()
