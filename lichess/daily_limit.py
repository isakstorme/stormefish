"""At most 100 games against other bots in any 24 hours, as Lichess asks. Games against people do not count.

Lichess itself is asked which games were played, so the count also survives a restart, and
includes games from another computer. When it cannot be asked, the answer is not to play bots.
At the limit, the bot also goes offline, so then people cannot play it either.
scripts/run_bot.sh copies this file into lichess-bot, where daily-limit.patch uses it, and
scripts/run_bot_tournaments.py uses it too.
"""
import json
import time
import urllib.request

LIMIT = 100
SPARE = 10  # at the limit, wait until so many games are free, not to go on and off for each
DAY = 24 * 3600
OVERLAP = 3 * 3600  # seconds: read these games again, since one may have been going on
RETRY = 60  # seconds to wait when Lichess did not answer


def bot_games(user, since):
    """The games against bots since a time, also one that is going on: {id: start time}."""
    url = (f"https://lichess.org/api/games/user/{user}"
           f"?since={int(since * 1000)}&moves=false&ongoing=true")
    call = urllib.request.Request(url, headers={"Accept": "application/x-ndjson"})
    found = {}
    with urllib.request.urlopen(call, timeout=20) as answer:
        for line in answer:
            if not line.strip():
                continue
            game = json.loads(line)
            players = [side.get("user", {}) for side in game["players"].values()]
            if any(p.get("title") == "BOT" and p["id"] != user.lower() for p in players):
                found[game["id"]] = game["createdAt"] / 1000
    return found


class DailyLimit:
    def __init__(self, user, limit=LIMIT, spare=SPARE, load=bot_games, clock=time.time):
        self.user, self.limit, self.spare = user, limit, spare
        self.load, self.clock = load, clock
        self.games = {}
        self.read_at = None  # when the games were last read
        self.free_at = 0  # no game against a bot before this time
        self.full = False  # the limit is reached, as far as the last count says
        self.reason = ""

    def wait(self):
        """Seconds until a game against a bot is allowed: 0 is now. `reason` says why not."""
        now = self.clock()
        if now < self.free_at:
            return self.free_at - now
        since = now - DAY
        try:
            new = self.load(self.user, max(since, (self.read_at or 0) - OVERLAP))
        except Exception as error:  # whatever it is, the bot must go on
            self.free_at = now + RETRY
            self.reason = f"Could not count the games against bots: {error}"
            return RETRY
        self.read_at = now
        self.games = {i: at for i, at in {**self.games, **new}.items() if at > since}
        self.reason = f"{len(self.games)} games against bots in 24 hours, the limit is {self.limit}"
        self.full = len(self.games) >= self.limit
        if not self.full:
            return 0
        # Free again when so many games are a day old that `spare` fewer than the limit are left.
        self.free_at = sorted(self.games.values())[-(self.limit - self.spare + 1)] + DAY
        return max(1, self.free_at - now)
