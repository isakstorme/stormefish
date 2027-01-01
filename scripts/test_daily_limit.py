#!/usr/bin/env python3
"""Tests lichess/daily_limit.py, without Lichess: python3 scripts/test_daily_limit.py"""
import io
import json
import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../lichess"))
import daily_limit  # noqa: E402
from daily_limit import DAY, RETRY, DailyLimit  # noqa: E402


class Lichess:
    def __init__(self, starts):
        self.now, self.starts, self.calls, self.down = 10 * DAY, starts, [], False

    def load(self, user, since):
        self.calls.append(since)
        if self.down:
            raise OSError("no answer")
        return {str(at): at for at in self.starts if at >= since}

    def limit(self, number=100, spare=1):
        return DailyLimit("Stormefish", number, spare, self.load, lambda: self.now)


class Tests(unittest.TestCase):
    def test_stops_at_the_limit_and_goes_on_later(self):
        lichess = Lichess([])
        now = lichess.now
        lichess.starts = [now - 1000 * i for i in range(1, 100)]  # 99 games, over 24 h
        recent = len([at for at in lichess.starts if at > now - DAY])
        limit = lichess.limit(recent + 1)
        self.assertEqual(limit.wait(), 0)
        lichess.starts.append(now)
        lichess.now += 10
        wait = limit.wait()
        oldest = min(at for at in lichess.starts if at > now - DAY)
        self.assertEqual(wait, oldest + DAY - lichess.now)
        calls = len(lichess.calls)
        lichess.now += wait - 1
        self.assertEqual(limit.wait(), 1)
        self.assertEqual(len(lichess.calls), calls)  # nothing to ask before that
        lichess.now += 1
        self.assertEqual(limit.wait(), 0)

    def test_far_above_the_limit(self):
        lichess = Lichess([])
        lichess.starts = [lichess.now - 600 * i for i in range(1, 126)]
        limit = lichess.limit()
        lichess.now += limit.wait()
        self.assertEqual(len([a for a in lichess.starts if a > lichess.now - DAY]), 99)
        self.assertEqual(limit.wait(), 0)

    def test_comes_back_with_games_to_spare(self):
        lichess = Lichess([])
        lichess.starts = [lichess.now - 600 * i for i in range(1, 101)]
        limit = lichess.limit(spare=10)
        lichess.now += limit.wait()
        self.assertTrue(limit.full)
        self.assertEqual(len([a for a in lichess.starts if a > lichess.now - DAY]), 90)
        self.assertEqual(limit.wait(), 0)
        self.assertFalse(limit.full)

    def test_no_games_against_bots_without_an_answer(self):
        lichess = Lichess([])
        limit = lichess.limit()
        lichess.down = True
        self.assertEqual(limit.wait(), RETRY)
        self.assertIn("no answer", limit.reason)
        self.assertFalse(limit.full)  # so the bot does not go offline
        lichess.down = False
        lichess.now += RETRY
        self.assertEqual(limit.wait(), 0)
        self.assertEqual(lichess.calls[-1], lichess.now - DAY)  # still the whole day

    def test_counts_only_bots(self):
        def game(name, opponent):
            return json.dumps({"id": name, "createdAt": 5000, "players": {
                "white": {"user": {"id": "stormefish", "title": "BOT"}}, "black": opponent}})
        lines = [game("bot", {"user": {"id": "x", "title": "BOT"}}), "",
                 game("person", {"user": {"id": "y"}}), game("master", {"user": {"id": "z", "title": "GM"}}),
                 game("anonymous", {})]
        answer = io.BytesIO("\n".join(lines).encode())
        with mock.patch.object(daily_limit.urllib.request, "urlopen", return_value=answer):
            self.assertEqual(daily_limit.bot_games("Stormefish", 0), {"bot": 5})


if __name__ == "__main__":
    unittest.main()
