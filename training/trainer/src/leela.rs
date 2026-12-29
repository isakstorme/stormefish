//! Reads the published self-play games of Leela Chess Zero in the binpack format, in
//! which Stockfish trains. See training/README.md for the file, its licence and the scale.
//!
//! The format: <https://github.com/nodchip/Stockfish/blob/17946c5954780ce4490dd4d11585d132cec8190f/docs/binpack.md>.
//! Only the crate `sfbinpack` (GPL-3.0) decodes it. The engine must not depend on it.

use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};

use bullet::value::loader::SfBinpackLoader;
use bulletformat::{BulletFormat, ChessBoard};
use sfbinpack::chess::{color::Color, r#move::MoveType};
use sfbinpack::{CompressedTrainingDataEntryReader, TrainingDataEntry};

use crate::{SCALE, data};

/// The score in these files at which the expected result is 73%, as SCALE is for our own.
/// Measured on samples of the file: a logistic curve fits the results of the games best at
/// 270 to 310.
pub const LEELA_SCALE: i32 = 280;
/// Scores from here on are not learned: 32002 marks positions to skip, and the others
/// are won anyway, many of them by an endgame table.
const MAX_SCORE: i16 = 10_000;
/// The file has blocks of about 1 MB, each with whole chains of positions. One in this many
/// is kept apart, about 200,000 quiet positions. A game can continue in the next block,
/// but that is one or two of thousands.
const TEST_BLOCKS: usize = 200;
/// No real block is near this size, so a larger one is an error in the file.
const MAX_BLOCK: usize = 100 << 20;
const BUFFER_MB: usize = 1024;

pub fn train_file(folder: &str) -> String {
    format!("{folder}/train.binpack")
}

/// The same rule as `is_quiet` in examples/selfplay.rs: not in check, and the move is not a
/// capture or promotion. A castling move is stored as the king taking its own rook.
fn is_quiet(entry: &TrainingDataEntry) -> bool {
    let (pos, mv) = (&entry.pos, entry.mv);
    entry.score.unsigned_abs() < MAX_SCORE as u16
        && match mv.mtype() {
            MoveType::Normal => !pos.occupied().is_set(mv.to().index()),
            MoveType::Castle => true,
            MoveType::Promotion | MoveType::EnPassant => false,
        }
        && !pos.is_checked(pos.side_to_move())
}

/// The quiet positions of the file, mixed, for training.
pub fn loader(folder: &str) -> SfBinpackLoader<fn(&TrainingDataEntry) -> bool> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    SfBinpackLoader::new(&train_file(folder), BUFFER_MB, threads, is_quiet)
}

/// As bullet stores it. Score and result are those of the side to move in the file, but
/// `from_raw` takes White's.
fn convert(entry: &TrainingDataEntry) -> Result<ChessBoard, String> {
    let pos = &entry.pos;
    let mut boards = [0u64; 8];
    for square in pos.occupied().iter() {
        let (kind, color) = pos.piece_at(square).parts();
        boards[(color == Color::Black) as usize] |= 1 << square.index();
        boards[2 + kind as usize] |= 1 << square.index();
    }
    let black = pos.side_to_move() == Color::Black;
    let sign = if black { -1 } else { 1 };
    let result = (1 + sign * entry.result) as f32 / 2.0;
    ChessBoard::from_raw(boards, black as usize, sign * entry.score, result)
}

/// The next block, without its header of 8 bytes. None at the end, and also if the last one
/// is not complete, as when only the first part of the file was downloaded.
fn next_block(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut header = Vec::new();
    input.by_ref().take(8).read_to_end(&mut header)?;
    if header.len() < 8 {
        return Ok(None);
    }
    let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    if &header[..4] != b"BINP" || size > MAX_BLOCK {
        return Err(io::Error::other("not a binpack file"));
    }
    let mut block = Vec::with_capacity(size);
    input.by_ref().take(size as u64).read_to_end(&mut block)?;
    Ok((block.len() == size).then_some(block))
}

/// Mixes the files by taking one block of each in turn, until all have ended. Keeps some
/// blocks apart and writes the others to `train_file` as they are. For `evaluate`, positions of both kinds are also written as `prepare` does, with the
/// score on our own scale.
pub fn prepare(folder: &str, mut inputs: Vec<impl Read>) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut train = BufWriter::new(File::create(train_file(folder))?);
    let mut trained_on = BufWriter::new(File::create(data::train_file(folder))?);
    let mut kept_apart = BufWriter::new(File::create(data::test_file(folder))?);
    let (mut blocks, mut tested, mut round) = (0, 0, 0);
    while !inputs.is_empty() {
        let mut taken = Vec::new();
        for mut input in std::mem::take(&mut inputs) {
            if let Some(block) = next_block(&mut input)? {
                taken.push(block);
                inputs.push(input);
            }
        }
        for block in taken {
            let sample = match round % TEST_BLOCKS {
                0 => Some(&mut kept_apart),
                1 => Some(&mut trained_on),
                _ => None,
            };
            if let Some(out) = sample {
                let entries = CompressedTrainingDataEntryReader::<File>::parse_chunk(&block);
                let mut boards = Vec::new();
                for entry in entries.iter().filter(|entry| is_quiet(entry)) {
                    let mut board = convert(entry).map_err(io::Error::other)?;
                    board.score = (board.score as i32 * SCALE / LEELA_SCALE) as i16;
                    boards.push(board);
                }
                ChessBoard::write_to_bin(out, &boards)?;
            }
            if round % TEST_BLOCKS == 0 {
                tested += 1;
            } else {
                train.write_all(b"BINP")?;
                train.write_all(&(block.len() as u32).to_le_bytes())?;
                train.write_all(&block)?;
            }
            blocks += 1;
        }
        round += 1;
    }
    if round < 2 {
        return Err(io::Error::other("fewer than two complete blocks"));
    }
    train.flush()?;
    trained_on.flush()?;
    kept_apart.flush()?;
    println!("{} blocks to train on, {tested} to test", blocks - tested);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use bullet_trainer::reader::DataReader;
    use sfbinpack::CompressedTrainingDataEntryWriter;
    use sfbinpack::chess::{coords::Square, r#move::Move, piece::Piece, position::Position};

    use super::*;

    fn sq(name: &str) -> Square {
        Square::from_string(name).unwrap()
    }

    fn entry(fen: &str, mv: Move, score: i16, result: i16) -> TrainingDataEntry {
        TrainingDataEntry { pos: Position::from_fen(fen).unwrap(), mv, score, ply: 20, result }
    }

    /// Made by hand, so that no data of others is in the repository.
    fn quiet() -> Vec<TrainingDataEntry> {
        vec![
            entry("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", Move::normal(sq("e2"), sq("e4")), 28, 1),
            entry("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1", Move::castle(sq("e1"), sq("h1")), 0, 0),
            entry("4k3/pp6/8/8/8/8/8/4K3 b - - 0 1", Move::normal(sq("a7"), sq("a6")), 700, 1),
            entry("4k3/8/8/8/8/8/PP6/4K3 b - - 0 1", Move::normal(sq("e8"), sq("e7")), -9_999, -1),
        ]
    }

    fn not_quiet() -> Vec<TrainingDataEntry> {
        vec![
            // Marked to be skipped, and won.
            entry("4k3/8/8/8/8/8/PP6/4K3 w - - 0 1", Move::normal(sq("a2"), sq("a3")), 32_002, 1),
            entry("4k3/8/8/8/8/8/PP6/4K3 b - - 0 1", Move::normal(sq("e8"), sq("e7")), -10_000, -1),
            // In check, captures and a promotion.
            entry("4k3/8/8/8/8/8/4R3/4K3 b - - 0 1", Move::normal(sq("e8"), sq("d8")), -500, -1),
            entry("4k3/8/8/3p4/4P3/8/8/4K3 w - - 0 1", Move::normal(sq("e4"), sq("d5")), 300, 1),
            entry("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", Move::en_passant(sq("e5"), sq("d6")), 300, 1),
            entry("8/P3k3/8/8/8/8/8/4K3 w - - 0 1", Move::promotion(sq("a7"), sq("a8"), Piece::WHITE_QUEEN), 900, 1),
        ]
    }

    fn block(entries: &[TrainingDataEntry]) -> Vec<u8> {
        let mut writer = CompressedTrainingDataEntryWriter::new_in_memory().unwrap();
        for entry in entries {
            writer.write_entry(entry).unwrap();
        }
        writer.into_bytes().unwrap()
    }

    fn key(board: &ChessBoard) -> (u64, Vec<(u8, u8)>, i16, u8, u8, u8) {
        (board.occ(), board.into_iter().collect(), board.score, board.result, board.ksq, board.opp_ksq)
    }

    #[test]
    fn only_quiet_positions() {
        assert!(quiet().iter().all(is_quiet));
        for entry in not_quiet() {
            assert!(!is_quiet(&entry), "{}", entry.pos.fen().unwrap());
        }
    }

    #[test]
    fn as_the_side_to_move_sees_it() {
        for entry in quiet() {
            let board = convert(&entry).unwrap();
            assert_eq!((board.score, board.result as i16), (entry.score, entry.result + 1));
            let sign = if entry.pos.side_to_move() == Color::Black { -1 } else { 1 };
            let text = format!("{} | {} | {:.1}", entry.pos.fen().unwrap(),
                sign * entry.score, (1 + sign * entry.result) as f32 / 2.0);
            let theirs: ChessBoard = text.parse().unwrap();
            assert_eq!((board.occ(), board.score, board.result, board.ksq, board.opp_ksq),
                (theirs.occ(), theirs.score, theirs.result, theirs.ksq, theirs.opp_ksq), "{text}");
        }
    }

    /// Training reads the same positions as `convert` gives, and none that is kept apart.
    #[test]
    fn prepare_and_load() {
        let folder = std::env::temp_dir().join(format!("stormefish-leela-{}", std::process::id()));
        let folder = folder.to_str().unwrap();
        // The second block is for training, and the last one is cut off.
        let mut both = quiet();
        both.extend(not_quiet());
        let mut file = block(&quiet()[..1]);
        file.extend(block(&both));
        let cut = block(&both);
        file.extend(&cut[..cut.len() - 1]);
        prepare(folder, vec![file.as_slice()]).unwrap();
        assert_eq!(fs::read(train_file(folder)).unwrap(), block(&both));
        assert_eq!(fs::metadata(data::test_file(folder)).unwrap().len(), 32);
        assert_eq!(fs::metadata(data::train_file(folder)).unwrap().len(), 4 * 32);

        let expected: BTreeSet<_> = quiet().iter().map(|entry| key(&convert(entry).unwrap())).collect();
        let mut loaded = BTreeSet::new();
        SfBinpackLoader::new(&train_file(folder), 1, 1, is_quiet).read_chunks(0, |boards: &[ChessBoard]| {
            loaded.extend(boards.iter().map(key));
            true
        });
        assert_eq!(loaded, expected);
        // Our own positions are not mixed up with these.
        assert!(data::prepare(folder, &["tests/sample.bin"]).is_err());
        assert_eq!(fs::metadata(data::train_file(folder)).unwrap().len(), 4 * 32);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn files_are_mixed_block_by_block() {
        let folder = std::env::temp_dir().join(format!("stormefish-mixed-{}", std::process::id()));
        let folder = folder.to_str().unwrap();
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| block(&quiet()[i..i + 1]));
        // The first block of each file is kept apart, and the second file is longer.
        let first = [&a[..], &b].concat();
        let second = [&a[..], &c, &d].concat();
        prepare(folder, vec![first.as_slice(), second.as_slice()]).unwrap();
        assert_eq!(fs::read(train_file(folder)).unwrap(), [b, c, d].concat());
        assert_eq!(fs::metadata(data::test_file(folder)).unwrap().len(), 2 * 32);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn other_files_are_refused() {
        assert!(next_block(&mut [0u8; 64].as_slice()).is_err());
        assert!(next_block(&mut [].as_slice()).unwrap().is_none());
    }
}
