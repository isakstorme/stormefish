//! Turns the files of examples/selfplay.rs into the format bullet trains on.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};

use bulletformat::{BulletFormat, ChessBoard};

/// One in this many games is kept apart, to measure the error on positions the
/// network has not seen.
const TEST_GAMES: u64 = 100;
const SEED: u64 = 1;

pub fn train_file(folder: &str) -> String {
    format!("{folder}/train.data")
}

pub fn test_file(folder: &str) -> String {
    format!("{folder}/test.data")
}

/// A record of examples/selfplay.rs, where the format is described, as seen by the
/// side to move: for Black, the board is turned and the colours are swapped.
fn convert(record: &[u8; 32]) -> Result<ChessBoard, String> {
    let mut occupied = u64::from_le_bytes(record[..8].try_into().unwrap());
    if occupied.count_ones() > 32 || record[26] > 2 || record[27] > 1 {
        return Err("not a self-play record".into());
    }
    // White, Black, then pawns to kings.
    let mut boards = [0u64; 8];
    let mut i = 0;
    while occupied != 0 {
        let square = occupied & occupied.wrapping_neg();
        let code = record[8 + i / 2] >> (4 * (i % 2)) & 15;
        if code & 7 > 5 {
            return Err("unknown piece".into());
        }
        boards[(code >> 3) as usize] |= square;
        boards[2 + (code & 7) as usize] |= square;
        occupied ^= square;
        i += 1;
    }
    let score = i16::from_le_bytes([record[24], record[25]]);
    ChessBoard::from_raw(boards, record[27] as usize, score, record[26] as f32 / 2.0)
}

/// Reads all games, keeps some apart, and writes the others in random order.
pub fn prepare(folder: &str, files: &[&str]) -> io::Result<()> {
    // `train` would use those instead.
    if fs::exists(crate::leela::train_file(folder))? {
        return Err(io::Error::other(format!("{folder} has positions of Leela: choose another folder")));
    }
    fs::create_dir_all(folder)?;
    let (mut train, mut test) = (Vec::new(), Vec::new());
    for file in files {
        let bytes = fs::read(file)?;
        // A file that was interrupted can end with half a record.
        let records = bytes.as_chunks::<32>().0;
        let (mut game, mut last_ply) = (0u64, 0);
        for record in records {
            // The ply only goes down when a new game starts.
            let ply = u16::from_le_bytes([record[30], record[31]]);
            game += (ply <= last_ply) as u64;
            last_ply = ply;
            let board = convert(record).map_err(|e| io::Error::other(format!("{file}: {e}")))?;
            if game % TEST_GAMES == 0 { test.push(board) } else { train.push(board) }
        }
        println!("{file}: {} positions", records.len());
    }
    shuffle(&mut train);
    write(&train_file(folder), &train)?;
    write(&test_file(folder), &test)?;
    println!("{} positions to train on, {} to test", train.len(), test.len());
    Ok(())
}

fn write(file: &str, boards: &[ChessBoard]) -> io::Result<()> {
    let mut out = BufWriter::new(File::create(file)?);
    ChessBoard::write_to_bin(&mut out, boards)?;
    out.flush()
}

fn shuffle(boards: &mut [ChessBoard]) {
    // SplitMix64
    let mut state = SEED;
    for i in (1..boards.len()).rev() {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        boards.swap(i, ((z ^ (z >> 31)) % (i as u64 + 1)) as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The records and texts come from `selfplay play` and `selfplay text`.
    #[test]
    fn same_as_from_text() {
        let records = include_bytes!("../tests/sample.bin").as_chunks::<32>().0;
        let lines: Vec<&str> = include_str!("../tests/sample.txt").lines().collect();
        assert_eq!(records.len(), lines.len());
        assert!(lines.iter().any(|line| line.contains(" b ")) && lines.iter().any(|line| line.contains(" w ")));
        for (record, line) in records.iter().zip(lines) {
            let (ours, theirs) = (convert(record).unwrap(), line.parse::<ChessBoard>().unwrap());
            // The text reader lists the pieces in another order for Black.
            let pieces = |board: ChessBoard| board.into_iter().collect::<std::collections::BTreeSet<_>>();
            assert_eq!(pieces(ours).len(), ours.occ().count_ones() as usize);
            assert_eq!((ours.score, ours.result, ours.ksq, ours.opp_ksq),
                (theirs.score, theirs.result, theirs.ksq, theirs.opp_ksq), "{line}");
            assert_eq!(ours.occ(), theirs.occ(), "{line}");
            if line.contains(" w ") {
                assert_eq!(pieces(ours), pieces(theirs), "{line}");
            }
        }
    }
}
