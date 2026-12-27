#!/usr/bin/env python3
"""Runs Stormefish on Lichess like run_bot_matchmaking.sh, and also joins arenas.

    scripts/run_bot_tournaments.py            run until Ctrl-C
    scripts/run_bot_tournaments.py --list     only show the arenas it would join

It looks at the arenas of every team the bot is a member of, and of the teams in TEAMS,
and joins when the organiser allows bots and the bot meets the other conditions. Humans
may play there too. Of arenas at the same time, it takes a team battle if there is one.

Shortly before the start, the bot restarts without challenges, so that no other game is in
the way, and afterwards with matchmaking again. Each restart lets the current game finish.

Before the first run, logged in as the bot on Lichess: join the teams, and give the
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
TOKEN_FILE = os.path.join(ROOT, "lichess.token")
TEAMS = ["active-bot-arena", "bots-games"]  # they hold tournaments for bots
PREPARE = 15 * 60  # seconds before the start: stop matchmaking
JOIN = 2 * 60  # seconds before the start: join
WORTH_IT = 20 * 60  # seconds that must be left of an arena that has started
LOOK_AGAIN = 3600  # seconds until it looks for new arenas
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


def end_time(arena):
    return start_time(arena) + arena["minutes"] * 60


def refusal(arena, teams):
    """Why the bot cannot play in this arena, or None. Takes the full details."""
    if not arena.get("botsAllowed"):
        return "bots are not allowed"
    if arena.get("variant") != "standard" or arena.get("position"):
        return "not normal chess"
    if arena.get("private"):
        return "private"
    if arena.get("isFinished"):
        return "finished"
    needed = arena.get("teamMember")
    if needed and needed not in teams:
        return f"the bot must first join https://lichess.org/team/{needed}"
    if "teamBattle" in arena and not battle_team(arena, teams):
        return "the bot is in none of the teams that play"
    # With the bot's token, Lichess judges the conditions, such as rating, for the bot.
    if not arena.get("verdicts", {}).get("accepted", True):
        failed = [v["condition"] for v in arena["verdicts"]["list"] if v["verdict"] != "ok"]
        return "conditions not met: " + ", ".join(failed)
    return None


def battle_team(arena, teams):
    """The bot's team in a team battle, or None."""
    return next((team for team in teams if team in arena["teamBattle"]["teams"]), None)


def teams_of(user, token):
    return [team["id"] for team in json.loads(request(f"/api/team/of/{user}", token=token))]


def upcoming(now, teams, token=None):
    """Arenas to come or with enough time left, soonest first, and why not to join them."""
    found = {}
    for team in dict.fromkeys(teams + TEAMS):
        lines = request(f"/api/team/{team}/arena?max=20").splitlines()
        for arena in (json.loads(line) for line in lines if line.strip()):
            if end_time(arena) - now > WORTH_IT and arena["id"] not in found:
                details = json.loads(request(f"/api/tournament/{arena['id']}", token=token))
                found[arena["id"]] = (start_time(arena), details, refusal(details, teams))
                time.sleep(1)
    return sorted(found.values(), key=lambda item: item[0])


def choose(arenas):
    """The next arena of (start, arena) pairs, soonest first, or None. When others overlap
    with the first one, a team battle goes before the rest."""
    if not arenas:
        return None
    end = end_time(arenas[0][1])
    overlapping = [item for item in arenas if item[0] < end]
    return next((item for item in overlapping if "teamBattle" in item[1]), arenas[0])


def describe(start, arena):
    clock = arena["clock"]
    when = datetime.datetime.fromtimestamp(start)
    return (f"{when:%a %d %b %H:%M}, {clock['limit'] / 60:g}+{clock['increment']}, "
            f"{arena['minutes']} minutes{', team battle' if 'teamBattle' in arena else ''}: https://lichess.org/tournament/{arena['id']}")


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


def play(bot, start, arena, token, teams, user):
    """Joins the arena and asks for a new game after every game, until the arena is over."""
    path = f"/api/tournament/{arena['id']}"
    end = start + arena["minutes"] * 60
    entry = {"team": battle_team(arena, teams)} if "teamBattle" in arena else {}
    while not bot.is_lichess_bot():  # the game before it can take a while
        wait(bot, time.time() + 5)
        if time.time() > end - WORTH_IT / 2:
            say("The game before the arena took too long; not joining.")
            return
    wait(bot, start - JOIN)
    reason = refusal(json.loads(request(path, token=token)), teams)
    if reason:
        say(f"Not joining: {reason}.")
        return
    try:
        request(path + "/join", entry, token)
    except urllib.error.HTTPError as error:
        say(f"Could not join: {error_text(error)}")
        return
    say("Joined " + describe(start, arena))
    try:
        wait(bot, start)
        while time.time() < end:
            try:
                status = json.loads(request(f"/api/users/status?ids={user}"))[0]
                if not status.get("playing"):
                    # Lichess pairs players who have the arena open. A bot has not, and
                    # must ask again: one request counts for a minute.
                    request(path + "/join", {**entry, "pairMeAsap": "true"}, token)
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
            announced = None
            while True:
                chosen = None
                try:
                    teams = teams_of(user, token)
                    chosen = choose([(start, arena)
                                     for start, arena, reason in upcoming(time.time(), teams, token)
                                     if not reason and arena["id"] not in seen])
                except (OSError, ValueError, KeyError) as error:
                    say(f"Could not read the arenas: {error_text(error)}")
                text = "Next arena: " + describe(*chosen) if chosen else "No arena found yet."
                if text != announced:
                    say(text)
                    announced = text
                # New arenas can appear, so look again before a long wait is over.
                if chosen and chosen[0] - PREPARE <= time.time() + LOOK_AGAIN:
                    break
                wait(bot, time.time() + LOOK_AGAIN)
            start, arena = chosen
            seen.add(arena["id"])
            wait(bot, start - PREPARE)
            say("Getting ready for the arena.")
            bot.start(challenges=0)
            try:
                play(bot, start, arena, token, teams, user)
            except (OSError, ValueError, KeyError) as error:
                say(f"Problem with the arena: {error_text(error)}")
    except (Stop, KeyboardInterrupt) as reason:
        say(str(reason) or "Stopping.")
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        bot.stop()


def main():
    if sys.argv[1:] == ["--list"]:
        token, teams = None, TEAMS
        if os.path.exists(TOKEN_FILE):
            token, user = read_token()
            teams = teams_of(user, token)
        else:
            print("No token here, so this is what a member of", " and ".join(TEAMS), "could join:")
        for start, arena, reason in upcoming(time.time(), teams, token):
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
