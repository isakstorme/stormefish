#!/usr/bin/env python3
"""Runs Stormefish on Lichess like run_bot_matchmaking.sh, and also joins bot arenas.

    scripts/run_bot_tournaments.py            run until Ctrl-C
    scripts/run_bot_tournaments.py --list     only show the arenas it would join

It only joins arenas of the teams in TEAMS, and only when Lichess says that bots are
allowed and every player who has signed up is a bot. Shortly before the start, the bot
restarts without challenges, so that no other game is in the way, and afterwards with
matchmaking again. Each restart lets the current game finish.

Games in an arena count for the limit of 100 games against bots in 24 hours: at the limit,
the bot does not join, or leaves the arena.

Before the first run, logged in as the bot on Lichess: join the team, and give the
token in lichess.token the permission "Create, update, and join tournaments".
"""
import datetime
import json
import os
import signal
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "lichess"))
from daily_limit import DailyLimit  # noqa: E402
TOKEN_FILE = os.path.join(ROOT, "lichess.token")
TEAMS = ["active-bot-arena"]
PREPARE = 15 * 60  # seconds before the start: stop matchmaking
JOIN = 2 * 60  # seconds before the start: join
SCOPE = "tournament:write"


class Stop(Exception):
    """Ctrl-C, or the bot has stopped."""


def say(text):
    print(f"[{datetime.datetime.now():%H:%M:%S}] {text}", flush=True)


def request(path, data=None, token=None):
    """The answer of the Lichess API. Waits a minute when Lichess asks for fewer requests."""
    headers = {"Accept": "application/x-ndjson, application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    body = None if data is None else urllib.parse.urlencode(data).encode()
    for attempt in range(3):
        try:
            call = urllib.request.Request("https://lichess.org" + path, body, headers)
            with urllib.request.urlopen(call, timeout=20) as answer:
                return answer.read().decode()
        except urllib.error.HTTPError as error:
            if error.code != 429 or attempt == 2:
                raise
            time.sleep(61)


def start_time(arena):
    """Seconds since 1970. The team's list has milliseconds, one arena a date."""
    at = arena["startsAt"]
    if isinstance(at, str):
        return datetime.datetime.fromisoformat(at.replace("Z", "+00:00")).timestamp()
    return at / 1000


def refusal(arena):
    """Why Stormefish should not play in this arena, or None. Takes the full details."""
    if not arena.get("botsAllowed"):
        return "bots are not allowed"
    if arena.get("teamMember") not in TEAMS or "teamBattle" in arena:
        return "it is not an arena of a bot team"
    if arena.get("variant") != "standard" or arena.get("position"):
        return "it is not normal chess"
    if arena.get("private") or arena.get("isFinished"):
        return "it is private or finished"
    players = arena.get("standing", {}).get("players", [])
    if any(player.get("title") != "BOT" for player in players):
        return "a player is not a bot"
    return None


def load(arena_id):
    """The details of an arena, with all its players: Lichess gives ten on a page."""
    details = json.loads(request(f"/api/tournament/{arena_id}"))
    players = details.setdefault("standing", {}).setdefault("players", [])
    for page in range(2, (details.get("nbPlayers", 0) + 9) // 10 + 1):
        time.sleep(1)
        more = json.loads(request(f"/api/tournament/{arena_id}?page={page}"))
        players += more.get("standing", {}).get("players", [])
    return details


def upcoming(now):
    """Arenas that have not started, soonest first, with a reason for those not to join."""
    found = []
    for team in TEAMS:
        lines = request(f"/api/team/{team}/arena?max=20").splitlines()
        for arena in (json.loads(line) for line in lines if line.strip()):
            if start_time(arena) > now:
                details = load(arena["id"])
                found.append((start_time(details), details, refusal(details)))
                time.sleep(1)
    return sorted(found, key=lambda item: item[0])


def describe(start, arena):
    clock = arena["clock"]
    when = datetime.datetime.fromtimestamp(start)
    return (f"{when:%a %d %b %H:%M}, {clock['limit'] / 60:g}+{clock['increment']}, "
            f"{arena['minutes']} minutes: https://lichess.org/tournament/{arena['id']}")


def read_token():
    try:
        with open(TOKEN_FILE) as file:
            token = file.read().strip()
    except FileNotFoundError:
        sys.exit("No Lichess token yet: run scripts/run_bot.sh first.")
    call = urllib.request.Request("https://lichess.org/api/token/test", token.encode(),
                                  {"Content-Type": "text/plain"})
    with urllib.request.urlopen(call, timeout=20) as answer:
        info = next(iter(json.load(answer).values()), None)
    if not info:
        sys.exit("Lichess does not recognise the token in lichess.token.")
    if SCOPE not in info["scopes"].split(","):
        sys.exit(f"The token in lichess.token may not join tournaments ({SCOPE}).\n"
                 "Logged in as the bot, make a new one, delete lichess.token, and run "
                 "scripts/run_bot.sh, which asks for it:\nhttps://lichess.org/account/oauth/"
                 "token/create?scopes[]=bot:play&scopes[]=tournament:write&description=Stormefish")
    return token, info["userId"]


class Bot:
    """The running scripts/run_bot.sh, which becomes lichess-bot."""

    def __init__(self):
        self.process = None

    def start(self, **settings):
        """Starts the bot. run_bot.sh first stops the one before it, after its game."""
        env = {**os.environ, **{f"STORMEFISH_{k.upper()}": str(v) for k, v in settings.items()}}
        # In its own session, so that Ctrl-C comes here first: the arena must be left before.
        self.process = subprocess.Popen([os.path.join(ROOT, "scripts/run_bot.sh")], env=env,
                                        stdin=subprocess.DEVNULL, start_new_session=True)

    def is_lichess_bot(self):
        command = subprocess.run(["ps", "-o", "args=", "-p", str(self.process.pid)],
                                 capture_output=True, text=True, check=False).stdout
        return "lichess-bot.py" in command

    def check(self):
        if self.process.poll() is not None:
            raise Stop("The bot has stopped, or was started somewhere else.")

    def stop(self):
        """Asks the bot to stop, and waits until its game is over."""
        if self.process and self.process.poll() is None:
            # Before it has become lichess-bot, the shell script does not react to SIGINT.
            self.process.send_signal(signal.SIGINT if self.is_lichess_bot() else signal.SIGTERM)
            say("Waiting for the current game to finish.")
            self.process.wait()


def wait(bot, until):
    while time.time() < until:
        bot.check()
        time.sleep(min(5, max(0.1, until - time.time())))


def error_text(error):
    if isinstance(error, urllib.error.HTTPError):
        return f"{error} {error.read().decode(errors='replace')[:200]}"
    return str(error)


def play(bot, start, arena, token, user):
    """Joins the arena and asks for a new game after every game, until the arena is over."""
    path = f"/api/tournament/{arena['id']}"
    end = start + arena["minutes"] * 60
    while not bot.is_lichess_bot():  # the game before it can take a while
        wait(bot, time.time() + 5)
        if time.time() > start + 0.8 * (end - start):
            say("The game before the arena took too long; not joining.")
            return
    wait(bot, start - JOIN)
    reason = refusal(load(arena["id"]))
    if reason:
        say(f"Not joining: {reason}.")
        return
    limit = DailyLimit(user)
    if limit.wait():
        say(f"Not joining: {limit.reason}.")
        return
    try:
        request(path + "/join", {}, token)
    except urllib.error.HTTPError as error:
        say(f"Could not join: {error_text(error)}")
        say(f"Is the bot a member of https://lichess.org/team/{arena['teamMember']}?")
        return
    say("Joined " + describe(start, arena))
    try:
        wait(bot, start)
        while time.time() < end:
            try:
                status = json.loads(request(f"/api/users/status?ids={user}"))[0]
                if not status.get("playing"):
                    if limit.wait():
                        say(f"Leaving the arena: {limit.reason}.")
                        request(path + "/withdraw", {}, token)
                        return
                    # Lichess pairs players who have the arena open. A bot has not, and
                    # must ask again: one request counts for a minute.
                    request(path + "/join", {"pairMeAsap": "true"}, token)
            except (OSError, ValueError, IndexError) as error:
                say(f"Could not ask for a game: {error_text(error)}")
            wait(bot, min(end, time.time() + 20))
    except (Stop, KeyboardInterrupt):
        try:
            request(path + "/withdraw", {}, token)
            say("Left the arena.")
        except OSError as error:
            say(f"Could not leave the arena: {error_text(error)}")
        raise
    say("The arena is over.")


def run():
    token, user = read_token()
    bot = Bot()
    seen = set()
    try:
        while True:
            say("Starting with matchmaking.")
            bot.start(matchmaking=1)
            chosen = None
            while not chosen:
                try:
                    arenas = [(start, arena) for start, arena, reason in upcoming(time.time())
                              if not reason and arena["id"] not in seen]
                    chosen = arenas[0] if arenas else None
                except (OSError, ValueError, KeyError) as error:
                    say(f"Could not read the arenas: {error_text(error)}")
                if not chosen:
                    say("No bot arena found; looking again in an hour.")
                    wait(bot, time.time() + 3600)
            start, arena = chosen
            seen.add(arena["id"])
            say("Next arena: " + describe(start, arena))
            wait(bot, start - PREPARE)
            say("Getting ready for the arena.")
            bot.start(challenges=0)
            try:
                play(bot, start, arena, token, user)
            except (OSError, ValueError, KeyError) as error:
                say(f"Problem with the arena: {error_text(error)}")
    except (Stop, KeyboardInterrupt) as reason:
        say(str(reason) or "Stopping.")
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        bot.stop()


def main():
    if sys.argv[1:] == ["--list"]:
        for start, arena, reason in upcoming(time.time()):
            print(describe(start, arena) + (f"  (not joined: {reason})" if reason else ""))
    elif sys.argv[1:]:
        sys.exit(__doc__)
    else:
        def stop(*_):
            raise KeyboardInterrupt
        signal.signal(signal.SIGTERM, stop)
        signal.signal(signal.SIGINT, stop)
        run()


if __name__ == "__main__":
    main()
