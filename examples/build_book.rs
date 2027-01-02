//! Builds a book of positions that Stormefish has searched in advance (the format is in
//! `src/searched_book.rs`). First count what people play, once:
//!
//!   build_book count <moves.txt> [min rating] [plies] [min games] < games.pgn
//!
//! It keeps positions from the first `plies` (default 30) that came up in at least
//! `min games` (default 10) games between players rated `min rating` (default 2000) or more.
//! The Lichess database (https://database.lichess.org, CC0) suits it, and the first part of
//! a month is enough: curl -r 0-419430399 <month>.pgn.zst | zstdcat | ...
//!
//! Then search. Stop it at any time, and run the same command to continue:
//!
//!   build_book search <moves.txt> <book> <positions> [option=value ...]
//!
//!   ms=30000     time for a position's best move; every other move gets at most the same
//!   searches=1   positions searched at the same time, with one thread each
//!   hash=128     MB for each search
//!   moves=3      save at most this many moves for a position
//!   margin=10    save moves at most this many centipawns worse than the best
//!   early=5      use `moves` and `margin` only for the first 5 moves of each side, and after
//!   late_moves=2   those at most this many moves,
//!   late_margin=10  at most this much worse; without `early`, all positions are treated alike
//!   black=1      as Black, save at most this many moves, at any time; 1 always plays the best
//!   share=0.02   follow the opponent's moves that are played at least this often
//!   games=10     ...and in at least this many games
//!
//! A book that was made without `early` or `black` can get one of them afterwards, without new
//! searches:
//!
//!   build_book thin <moves.txt> <book> <new book> [the options of the book, and the new one]
//!
//! It starts from the first position, for both colours. On Stormefish's turn it follows the
//! moves in the book, which the engine picks from at random, and on the opponent's turn the
//! moves from the games. So every position has a probability, and the most likely one is
//! searched next: whenever it stops, the book has the positions that matter most.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use stormefish::pgn::{Game, read_games};
use stormefish::position::Position;
use stormefish::san::parse_san;
use stormefish::search::Searcher;
use stormefish::searched_book::{FORMAT, SearchedBook, key};
use stormefish::time::Limits;
use stormefish::types::{Color, Move};

const USAGE: &str = "usage: build_book count <moves.txt> [min rating] [plies] [min games] < games.pgn
       build_book search <moves.txt> <book> <positions> [ms=30000] [searches=1] [hash=128]
                  [moves=3] [margin=10] [early=<moves> late_moves=<moves> late_margin=<margin>]
                  [black=<moves>] [share=0.02] [games=10]
       build_book thin <moves.txt> <book> <new book> [the same options]";
/// The book ends here, also when pieces go back and forth.
const MAX_PLIES: usize = 60;

type Error = Box<dyn std::error::Error>;
type Scored = Vec<(Move, i32)>;

/// The file that `Counts` writes.
struct Games(HashMap<String, Vec<(String, u64)>>);

impl Games {
    fn parse(text: &str) -> Self {
        let line = |line: &str| {
            let (key, moves) = line.split_once('\t')?;
            let moves = moves
                .split_whitespace()
                .filter_map(|m| m.split_once(':'))
                .filter_map(|(mv, n)| Some((mv.to_owned(), n.parse().ok()?)))
                .collect();
            Some((key.to_owned(), moves))
        };
        Self(text.lines().filter_map(line).collect())
    }

    /// The legal moves in a position, with the number of games.
    fn moves(&self, board: &Position) -> Vec<(Move, u64)> {
        let Some(moves) = self.0.get(&key(board)) else { return Vec::new() };
        moves.iter().filter_map(|(mv, n)| Some((board.parse_move(mv)?, *n))).collect()
    }
}

/// How often each move was played in each position.
#[derive(Default)]
struct Counts(HashMap<String, HashMap<Move, u64>>);

impl Counts {
    fn add(&mut self, game: &Game, min_rating: u32, plies: usize) -> bool {
        let strong = |name| game.tag(name).parse().unwrap_or(0) >= min_rating;
        if !game.is_standard()
            || game.is_ultrabullet()
            || !(strong("WhiteElo") && strong("BlackElo"))
        {
            return false;
        }
        let mut board = Position::default();
        for san in game.moves().iter().take(plies) {
            let Some(mv) = parse_san(&board, san) else { break };
            *self.0.entry(key(&board)).or_default().entry(mv).or_default() += 1;
            board.play(mv);
        }
        true
    }

    /// One position per line, `<position><TAB><uci move>:<games> <uci move>:<games> ...`,
    /// where the position is the first four FEN fields. `Games` reads it.
    fn write(&self, mut out: impl Write, min_games: u64) -> io::Result<usize> {
        let mut positions: Vec<_> =
            self.0.iter().filter(|(_, moves)| moves.values().sum::<u64>() >= min_games).collect();
        positions.sort_by_key(|(key, _)| *key);
        for (key, moves) in &positions {
            let mut moves: Vec<_> = moves.iter().map(|(mv, n)| (*n, mv.to_string())).collect();
            moves.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            let moves: Vec<String> = moves.iter().map(|(n, mv)| format!("{mv}:{n}")).collect();
            writeln!(out, "{key}\t{}", moves.join(" "))?;
        }
        Ok(positions.len())
    }
}

/// Which moves to save for a position: at most `moves`, and at most `margin` worse than the best.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Choice {
    moves: usize,
    margin: i32,
}

/// The choice early in the game, where variety costs little, and later.
#[derive(Clone, Copy, Debug)]
struct Choices {
    early: Choice,
    /// From this ply on, another choice.
    late: Option<(usize, Choice)>,
    /// At most this many moves as Black.
    black: Option<usize>,
}

impl Choices {
    fn at(&self, ply: usize, us: Color) -> Choice {
        let choice = match self.late {
            Some((from, late)) if ply >= from => late,
            _ => self.early,
        };
        match self.black {
            Some(most) if us == Color::Black => Choice { moves: choice.moves.min(most), ..choice },
            _ => choice,
        }
    }
}

/// Which of the opponent's moves to follow.
struct Opponent {
    games: Games,
    min_share: f64,
    min_games: u64,
}

impl Opponent {
    /// The moves to follow and how likely each is. The rest is the chance of another move.
    fn moves(&self, board: &Position) -> Vec<(Move, f64)> {
        let moves = self.games.moves(board);
        let total: u64 = moves.iter().map(|(_, n)| n).sum();
        moves
            .iter()
            .filter(|(_, n)| *n >= self.min_games)
            .map(|&(mv, n)| (mv, n as f64 / total as f64))
            .filter(|(_, share)| *share >= self.min_share)
            .collect()
    }
}

/// The book and its file. The file is all that has to be kept to continue later.
struct Building {
    opponent: Opponent,
    book: SearchedBook,
    file: File,
    /// Positions that are being searched now.
    searching: BTreeSet<String>,
}

impl Building {
    /// Starts a new book, or continues one that was made with the same `settings`.
    fn open(path: &str, settings: &str, opponent: Opponent) -> Result<Building, Error> {
        let header = format!("{FORMAT}\n# {settings}\n");
        let mut file =
            OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        // Two builders would save the same positions. The lock ends with the program.
        file.try_lock().map_err(|e| match e {
            TryLockError::WouldBlock => format!("{path} is in use by another build_book"),
            TryLockError::Error(e) => format!("cannot lock {path}: {e}"),
        })?;
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        if text.is_empty() {
            file.write_all(header.as_bytes())?;
            text = header.clone();
        }
        // The last line may be unfinished, if the computer stopped while writing it.
        let whole = text.rfind('\n').map_or(0, |i| i + 1);
        let book = SearchedBook::parse(&text[..whole]).map_err(|e| format!("{path}: {e}"))?;
        if !text.starts_with(&header) {
            let found = text.lines().nth(1).unwrap_or_default();
            return Err(format!(
                "{path} was made with other settings, and the scores would not be comparable:\n\
                 it has {found}\n   not # {settings}"
            )
            .into());
        }
        if whole < text.len() {
            // Not opened for appending, since Windows does not allow this then.
            file.set_len(whole as u64)?;
            file.seek(SeekFrom::End(0))?;
        }
        Ok(Building { opponent, book, file, searching: BTreeSet::new() })
    }

    /// The most likely position that is still to be searched, with its probability and ply.
    ///
    /// This walks through the whole book every time, so the probabilities are always right:
    /// when a second way to a position is found, everything after it becomes more likely too.
    /// It can take a few tenths of a second in a book of thousands of positions, which is
    /// little next to a search of many seconds.
    fn next(&self) -> Option<(f64, usize, Position)> {
        let mut waiting: BTreeMap<String, (f64, usize, Position)> = BTreeMap::new();
        walk(&self.opponent, &self.book, |key, chance, ply, board| {
            let missing = self.book.get(board).is_none();
            if missing && !self.searching.contains(key) && !board.legal_moves().is_empty() {
                let entry = waiting.entry(key.to_owned()).or_insert((0.0, ply, board.clone()));
                entry.0 += chance;
                entry.1 = entry.1.min(ply);
            }
        });
        waiting.into_values().max_by(|a, b| a.0.total_cmp(&b.0))
    }

    fn save(&mut self, board: &Position, moves: Scored) -> io::Result<()> {
        // One write for the whole line, so that a stop hardly ever cuts it in two.
        self.file.write_all(SearchedBook::line(board, &moves).as_bytes())?;
        self.searching.remove(&key(board));
        self.book.insert(board, moves);
        Ok(())
    }
}

/// Goes through the positions where Stormefish is to move, for both colours, as far as the book
/// leads. Calls `visit` with the key, probability and ply of each, once for every ply at which
/// it comes up.
fn walk(
    opponent: &Opponent,
    book: &SearchedBook,
    mut visit: impl FnMut(&str, f64, usize, &Position),
) {
    for us in [Color::White, Color::Black] {
        let mut now = BTreeMap::from([(key(&Position::default()), (0.5, Position::default()))]);
        for ply in 0..MAX_PLIES {
            let mut after: BTreeMap<String, (f64, Position)> = BTreeMap::new();
            for (position, (chance, board)) in now {
                let moves = if board.side_to_move() != us {
                    opponent.moves(&board)
                } else {
                    visit(&position, chance, ply, &board);
                    let moves = book.get(&board).unwrap_or_default();
                    moves.iter().map(|&(mv, _)| (mv, 1.0 / moves.len() as f64)).collect()
                };
                for (mv, share) in moves {
                    let mut next = board.clone();
                    next.play(mv);
                    after.entry(key(&next)).or_insert((0.0, next)).0 += chance * share;
                }
            }
            now = after;
        }
    }
}

/// Takes out the moves that `choices` would not save, for a book made with a wider choice.
/// Keeps the order of the lines, and all positions: some may no longer come up.
fn thin(text: &str, header: &str, opponent: &Opponent, choices: &Choices) -> Result<String, String> {
    let book = SearchedBook::parse(text)?;
    let mut plies: HashMap<String, usize> = HashMap::new();
    walk(opponent, &book, |key, _, ply, _| {
        plies.entry(key.to_owned()).and_modify(|p| *p = ply.min(*p)).or_insert(ply);
    });
    let mut out = header.to_owned();
    for line in text.split_inclusive('\n').skip(2) {
        let Some((position, _)) = line.split_once('\t') else {
            out += line; // a note
            continue;
        };
        let board: Position = format!("{position} 0 1").parse().map_err(|e| format!("{e}"))?;
        let choice = choices.at(plies.get(position).copied().unwrap_or(MAX_PLIES), board.side_to_move());
        let mut moves = book.get(&board).unwrap_or_default().to_vec();
        let best = moves.iter().map(|&(_, score)| score).max().unwrap_or(0);
        moves.retain(|&(_, score)| score >= best - choice.margin);
        moves.truncate(choice.moves);
        out += &SearchedBook::line(&board, &moves);
    }
    Ok(out)
}

/// Searches positions until the book has `total`, or none are left. Several threads can run
/// this at the same time; `changed` tells them that a search is done.
fn work(
    building: &Mutex<Building>,
    changed: &Condvar,
    total: usize,
    mut search: impl FnMut(&Position, usize) -> Scored,
) -> io::Result<()> {
    let mut b = building.lock().unwrap();
    while b.book.len() + b.searching.len() < total {
        let Some((chance, ply, board)) = b.next() else {
            if b.searching.is_empty() {
                break;
            }
            // The searches that are running may lead to new positions.
            b = changed.wait(b).unwrap();
            continue;
        };
        b.searching.insert(key(&board));
        drop(b);
        let moves = search(&board, ply);
        b = building.lock().unwrap();
        let line = SearchedBook::line(&board, &moves);
        b.save(&board, moves)?;
        eprint!("{}/{total}, probability {chance:.5}: {line}", b.book.len());
        changed.notify_all();
    }
    Ok(())
}

/// Finds the best move and its score, then the best of the other moves, and so on, until a
/// move is more than `margin` worse.
///
/// Each score is that of a full search, unlike what the first search knows about the other
/// moves: only that they are not better. The scores are comparable since all come from the
/// same depth. A move that cannot be searched that deep within `limits` is left out. A depth
/// that was not finished does not count, since its best move has no score yet.
fn search_moves(
    searcher: &mut Searcher,
    board: &Position,
    mut limits: Limits,
    max_moves: usize,
    margin: i32,
) -> Scored {
    // Then the result does not depend on the positions searched before.
    searcher.new_game();
    searcher.excluded.clear();
    let mut moves = Scored::new();
    while moves.len() < max_moves {
        if searcher.search(board, &[], &limits).is_none() {
            break;
        }
        let Some((depth, mv, score)) = searcher.finished() else {
            if moves.is_empty() {
                // Not even one depth in this time, so take what it needs.
                limits = Limits { depth: Some(1), ..Default::default() };
                continue;
            }
            break;
        };
        if limits.depth.is_some_and(|wanted| depth < wanted)
            || moves.iter().any(|&(_, better)| score < better - margin)
        {
            break;
        }
        limits.depth = Some(depth);
        moves.push((mv, score));
        searcher.excluded.push(mv);
    }
    // A later search can find a higher score than the first one.
    moves.sort_by_key(|&(_, score)| -score);
    let best = moves[0].1;
    moves.retain(|&(_, score)| score >= best - margin);
    moves
}

fn count(args: &[String]) -> Result<(), Error> {
    let (path, rest) = args.split_first().ok_or(USAGE)?;
    let number = |i: usize, default: u32| rest.get(i).map_or(Ok(default), |text| text.parse());
    let (min_rating, plies, min_games) = (number(0, 2000)?, number(1, 30)?, number(2, 10)?);
    let mut counts = Counts::default();
    let (mut games, mut used) = (0, 0);
    read_games(io::stdin().lock(), |game| {
        games += 1;
        used += counts.add(game, min_rating, plies as usize) as u64;
    })?;
    if used == 0 {
        return Err(format!("none of the {games} games can be used").into());
    }
    let mut out = BufWriter::new(File::create(path)?);
    writeln!(out, "# How often each move was played in {used} games of players rated {min_rating}")?;
    writeln!(out, "# or more. Made by examples/build_book.rs.")?;
    let positions = counts.write(&mut out, min_games.into())?;
    out.flush()?;
    eprintln!("{used} of {games} games used; wrote {positions} positions");
    Ok(())
}

/// What `search` and `thin` are told by their options.
struct Settings {
    ms: u64,
    searches: usize,
    hash: usize,
    choices: Choices,
    min_share: f64,
    min_games: u64,
}

impl Settings {
    fn parse(options: &[String]) -> Result<Self, Error> {
        let (mut ms, mut searches, mut hash, mut moves, mut margin) = (30_000, 1, 128, 3, 10);
        let (mut min_share, mut min_games) = (0.02, 10);
        let (mut early, mut late_moves, mut late_margin, mut black) = (None, None, None, None);
        for option in options {
            match option.split_once('=').ok_or(USAGE)? {
                ("ms", value) => ms = value.parse()?,
                ("searches", value) => searches = value.parse()?,
                ("hash", value) => hash = value.parse()?,
                ("moves", value) => moves = value.parse()?,
                ("margin", value) => margin = value.parse()?,
                ("early", value) => early = Some(value.parse::<usize>()?),
                ("late_moves", value) => late_moves = Some(value.parse()?),
                ("late_margin", value) => late_margin = Some(value.parse()?),
                ("black", value) => black = Some(value.parse()?),
                ("share", value) => min_share = value.parse()?,
                ("games", value) => min_games = value.parse()?,
                _ => return Err(USAGE.into()),
            }
        }
        let late = match (early, late_moves, late_margin) {
            (Some(early), Some(moves), Some(margin)) => Some((2 * early, Choice { moves, margin })),
            (None, None, None) => None,
            _ => return Err("early, late_moves and late_margin belong together".into()),
        };
        let choices = Choices { early: Choice { moves, margin }, late, black };
        let wrong = |c: Choice| c.moves == 0 || c.margin < 0;
        if ms == 0 || searches == 0 || hash == 0 || wrong(choices.early) || late.is_some_and(|l| wrong(l.1)) || black == Some(0) {
            return Err("ms, searches, hash and moves must be at least 1, and margins at least 0".into());
        }
        Ok(Settings { ms, searches, hash, choices, min_share, min_games })
    }

    fn opponent(&self, games: &str) -> Result<Opponent, Error> {
        let games = Games::parse(&std::fs::read_to_string(games).map_err(|e| format!("{games}: {e}"))?);
        let opponent = Opponent { games, min_share: self.min_share, min_games: self.min_games };
        if opponent.moves(&Position::default()).is_empty() {
            return Err("the first file has no moves for the first position; make it with count".into());
        }
        Ok(opponent)
    }

    /// What the scores depend on. The network is named by a checksum (FNV-1a), since a new one
    /// does not always get a new version number.
    fn scores(&self) -> String {
        let network = stormefish::network::FILE
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        let version = env!("CARGO_PKG_VERSION");
        format!("Stormefish {version}, network {network:016x}, ms={} hash={}", self.ms, self.hash)
    }

    /// What the scores and the choice of moves depend on, for the second line of the book.
    fn text(&self) -> String {
        let Choices { early, late, black } = self.choices;
        let mut text = format!("{} moves={} margin={}", self.scores(), early.moves, early.margin);
        if let Some((from, late)) = late {
            text += &format!(" early={} late_moves={} late_margin={}", from / 2, late.moves, late.margin);
        }
        if let Some(most) = black {
            text += &format!(" black={most}");
        }
        text
    }
}

fn thin_file(args: &[String]) -> Result<(), Error> {
    let [games, old, new, options @ ..] = args else { return Err(USAGE.into()) };
    let settings = Settings::parse(options)?;
    let text = std::fs::read_to_string(old).map_err(|e| format!("{old}: {e}"))?;
    // Without the newest restriction: `black`, or else `early`.
    let before = match settings.choices {
        choices @ Choices { black: Some(_), .. } => Choices { black: None, ..choices },
        choices => Choices { late: None, ..choices },
    };
    let before = Settings { choices: before, ..settings };
    if !text.starts_with(&format!("{FORMAT}\n# {}\n", before.text())) {
        return Err(format!("{old} was not made with {}", before.text()).into());
    }
    let header = format!("{FORMAT}\n# {}\n", settings.text());
    let thinned = thin(&text, &header, &settings.opponent(games)?, &settings.choices)?;
    // Never over an existing book.
    File::create_new(new).map_err(|e| format!("{new}: {e}"))?.write_all(thinned.as_bytes())?;
    Ok(())
}

fn search(args: &[String]) -> Result<(), Error> {
    let [games, path, total, options @ ..] = args else { return Err(USAGE.into()) };
    let total: usize = total.parse()?;
    let settings = Settings::parse(options)?;
    let (ms, hash, choices) = (settings.ms, settings.hash, settings.choices);
    let opponent = settings.opponent(games)?;
    let building = Mutex::new(Building::open(path, &settings.text(), opponent)?);
    let changed = Condvar::new();
    std::thread::scope(|scope| {
        for _ in 0..settings.searches {
            std::thread::Builder::new()
                .stack_size(32 << 20)
                .spawn_scoped(scope, || {
                    let mut searcher = Searcher::new(hash, Arc::default());
                    let time = Some(Duration::from_millis(ms));
                    let limits = Limits { movetime: time, ..Default::default() };
                    let result = work(&building, &changed, total, |board, ply| {
                        let Choice { moves, margin } = choices.at(ply, board.side_to_move());
                        search_moves(&mut searcher, board, limits.clone(), moves, margin)
                    });
                    if let Err(e) = result {
                        eprintln!("cannot write {path}: {e}");
                        std::process::exit(1);
                    }
                })
                .expect("failed to start a search thread");
        }
    });
    let len = building.into_inner().unwrap().book.len();
    if len < total {
        eprintln!("only {len} positions: for more, count more games or lower share and games");
    }
    Ok(())
}

fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.split_first() {
        Some((command, rest)) if command == "count" => count(rest),
        Some((command, rest)) if command == "search" => search(rest),
        Some((command, rest)) if command == "thin" => thin_file(rest),
        _ => Err(USAGE.into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PGN: &str = "[WhiteElo \"2100\"]\n[BlackElo \"2000\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 *\n\n\
                       [WhiteElo \"2100\"]\n[BlackElo \"2000\"]\n\n1. Nf3 Nc6 2. e4 e5 3. Bc4 Bc5 *\n\n\
                       [WhiteElo \"2100\"]\n[BlackElo \"2000\"]\n\n1. e4 c5 2. Nf3 d6 3. d4 *\n\n\
                       [WhiteElo \"2100\"]\n[BlackElo \"1999\"]\n\n1. a4 *\n";

    #[test]
    fn illegal_moves_and_comments_are_skipped() {
        let start = Position::default();
        let games = Games::parse(&format!("# note\n{}\te2e4:3 e2e5:9 d2d4:x\n", key(&start)));
        assert_eq!(games.moves(&start), [("e2e4".parse().unwrap(), 3)]);
    }

    fn opponent() -> Opponent {
        let mut counts = Counts::default();
        let mut used = 0;
        read_games(PGN.as_bytes(), |game| used += counts.add(game, 2000, 30) as u32).unwrap();
        assert_eq!(used, 3);
        let mut text = Vec::new();
        counts.write(&mut text, 1).unwrap();
        let games = Games::parse(std::str::from_utf8(&text).unwrap());
        Opponent { games, min_share: 0.0, min_games: 1 }
    }

    /// An empty place for a book, in the system's folder for temporary files.
    fn temporary(name: &str) -> String {
        let path = std::env::temp_dir().join(format!("stormefish-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path.to_str().unwrap().to_owned()
    }

    /// Runs with a fast replacement for the search: it plays what the games have.
    /// Returns the positions it searched.
    fn run(path: &str, total: usize, threads: usize) -> Vec<String> {
        let building = Mutex::new(Building::open(path, "test", opponent()).unwrap());
        let (changed, games) = (Condvar::new(), opponent().games);
        let searched = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    let search = |board: &Position, _| {
                        searched.lock().unwrap().push(key(board));
                        let moves: Scored =
                            games.moves(board).iter().map(|&(mv, n)| (mv, n as i32)).collect();
                        if moves.is_empty() { vec![(board.legal_moves()[0], 0)] } else { moves }
                    };
                    work(&building, &changed, total, search).unwrap();
                });
            }
        });
        searched.into_inner().unwrap()
    }

    #[test]
    fn follows_the_moves_of_the_opponent() {
        let mut opponent = opponent();
        let moves = |opponent: &Opponent| -> Vec<String> {
            let moves = opponent.moves(&Position::default());
            moves.iter().map(|(mv, share)| format!("{mv} {share:.2}")).collect()
        };
        assert_eq!(moves(&opponent), ["e2e4 0.67", "g1f3 0.33"]);
        opponent.min_games = 2;
        assert_eq!(moves(&opponent), ["e2e4 0.67"]);
        (opponent.min_games, opponent.min_share) = (1, 0.7);
        assert!(moves(&opponent).is_empty());
    }

    #[test]
    fn searches_likely_positions_first_and_each_once() {
        let path = temporary("order");
        let searched = run(&path, 100, 1);
        assert_eq!(searched[0], key(&Position::default()));
        // As Black, two of three games start with e4.
        assert!(searched[1].contains("/4P3/8/PPPP1PPP/"), "{searched:?}");
        // Both move orders lead to 1. e4 e5 2. Nf3 Nc6, for White and for Black.
        let unique: BTreeSet<&String> = searched.iter().collect();
        assert_eq!(unique.len(), searched.len());
        // Several threads end with the same positions.
        let parallel = temporary("parallel");
        assert_eq!(run(&parallel, 100, 3).len(), searched.len());
        assert_eq!(SearchedBook::load(&path), SearchedBook::load(&parallel));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(parallel).unwrap();
    }

    #[test]
    fn continues_after_a_stop() {
        let (path, whole) = (temporary("stop"), temporary("whole"));
        let all = run(&whole, 8, 1);
        assert_eq!(all.len(), 8);
        let mut searched = run(&path, 3, 1);
        // Stopped while writing a line.
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"rnbqkbnr/pppp").unwrap();
        searched.extend(run(&path, 8, 1));
        assert_eq!(searched, all);
        let read = |path: &str| std::fs::read_to_string(path).unwrap();
        assert_eq!(read(&path), read(&whole));
        assert!(run(&path, 8, 1).is_empty());

        // Another version, or a file that is not a book, is refused and left alone.
        assert!(Building::open(&path, "other", opponent()).is_err());
        assert_eq!(read(&path), read(&whole));
        std::fs::write(&path, "my notes").unwrap();
        assert!(Building::open(&path, "test", opponent()).is_err());
        assert_eq!(read(&path), "my notes");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(whole).unwrap();
    }

    #[test]
    fn more_choice_early_than_later() {
        let early = Choice { moves: 5, margin: 25 };
        let late = Choice { moves: 2, margin: 10 };
        let choices = Choices { early, late: Some((2, late)), black: None };
        for us in [Color::White, Color::Black] {
            assert_eq!([0, 1, 2, 9].map(|ply| choices.at(ply, us)), [early, early, late, late]);
            assert_eq!(Choices { late: None, ..choices }.at(50, us), early);
        }

        // The first position is early. After 1. e4 e5, White is at ply 2.
        let start = Position::default();
        let mut later = start.clone();
        for mv in ["e2e4", "e7e5"] {
            later.play(mv.parse().unwrap());
        }
        let scored = |moves: &[(&str, i32)]| -> Scored {
            moves.iter().map(|(mv, score)| (mv.parse().unwrap(), *score)).collect()
        };
        let first = SearchedBook::line(&start, &scored(&[("e2e4", 50), ("d2d4", 40), ("g1f3", 26)]));
        let wide = [("g1f3", 50), ("b1c3", 41), ("f1c4", 40), ("d2d4", 30)];
        let text = format!("{FORMAT}\n# wide\n# note\n{first}{}", SearchedBook::line(&later, &scored(&wide)));
        let header = format!("{FORMAT}\n# thin\n");
        let thinned = thin(&text, &header, &opponent(), &choices).unwrap();
        let second = SearchedBook::line(&later, &scored(&wide[..2]));
        assert_eq!(thinned, format!("{header}# note\n{first}{second}"));
    }

    #[test]
    fn black_can_have_less_choice() {
        let early = Choice { moves: 5, margin: 25 };
        let late = Choice { moves: 2, margin: 10 };
        let choices = Choices { early, late: Some((2, late)), black: Some(1) };
        assert_eq!([0, 2].map(|ply| choices.at(ply, Color::White)), [early, late]);
        assert_eq!([1, 3].map(|ply| choices.at(ply, Color::Black).moves), [1, 1]);

        let start = Position::default();
        let mut reply = start.clone();
        reply.play("e2e4".parse().unwrap());
        let scored = |moves: &[(&str, i32)]| -> Scored {
            moves.iter().map(|(mv, score)| (mv.parse().unwrap(), *score)).collect()
        };
        let white = SearchedBook::line(&start, &scored(&[("e2e4", 50), ("d2d4", 40)]));
        let black = [("c7c5", -32), ("e7e5", -43), ("e7e6", -46)];
        let text = format!("{FORMAT}\n# wide\n{white}{}", SearchedBook::line(&reply, &scored(&black)));
        let header = format!("{FORMAT}\n# thin\n");
        let thinned = thin(&text, &header, &opponent(), &choices).unwrap();
        let best = SearchedBook::line(&reply, &scored(&black[..1]));
        assert_eq!(thinned, format!("{header}{white}{best}"));
    }

    #[test]
    fn two_builders_cannot_share_a_book() {
        let path = temporary("lock");
        let first = Building::open(&path, "test", opponent()).unwrap();
        let second = Building::open(&path, "test", opponent()).err().unwrap();
        assert!(second.to_string().contains("in use"), "{second}");
        drop(first);
        assert!(Building::open(&path, "test", opponent()).is_ok());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn scores_belong_to_their_moves() {
        let fen = "r1bq1rk1/p2nbppp/1p2pn2/2pp4/3P1B2/2PBPN2/PP1N1PPP/R2Q1RK1 w - - 0 1";
        let board = fen.parse().unwrap();
        let mut searcher = Searcher::new(8, Arc::default());
        // The best move of every depth, which is the same every time.
        let by_depth: Vec<Scored> = (1..=12)
            .map(|depth| {
                let limits = Limits { depth: Some(depth), ..Default::default() };
                search_moves(&mut searcher, &board, limits, 1, 10)
            })
            .collect();
        // Stopping in the middle of a depth gives one of them.
        let mut cut_short = 0;
        for nodes in (1..=40).map(|n| n * 1000).chain([1]) {
            let limits = Limits { nodes: Some(nodes), ..Default::default() };
            let moves = search_moves(&mut searcher, &board, limits.clone(), 1, 10);
            assert!(by_depth.contains(&moves), "{nodes} nodes: {moves:?}");
            searcher.new_game();
            searcher.excluded.clear();
            cut_short += (searcher.search(&board, &[], &limits) != Some(moves[0])) as u32;
        }
        assert!(cut_short > 0, "the test needs a depth that was stopped after a new best move");
    }

    #[test]
    fn saves_moves_that_are_almost_as_good() {
        let mut searcher = Searcher::new(8, Arc::default());
        let mut search = |fen: &str, max_moves, margin| {
            // Long enough for the few depths that a mate or a queen needs.
            let limits =
                Limits { movetime: Some(Duration::from_millis(100)), ..Default::default() };
            search_moves(&mut searcher, &fen.parse().unwrap(), limits, max_moves, margin)
        };
        // Only one move wins the queen.
        let moves = search("3qk3/8/8/8/8/8/8/3RK3 w - - 0 1", 3, 50);
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].0.to_string(), "d1d8");
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(search(start, 1, 1000).len(), 1);
        let moves = search(start, 3, 1000);
        assert!(moves.iter().all(|&(_, score)| score <= moves[0].1), "{moves:?}");
        let different: BTreeSet<String> = moves.iter().map(|(mv, _)| mv.to_string()).collect();
        assert_eq!(different.len(), moves.len());
    }
}
