//! Checks our own move generator: against the known perft counts, and move by
//! move against cozy-chess.

use cozy_chess::Board;
use cozy_chess::util::{display_san_move, display_uci_move};
use stormefish::perft::perft;
use stormefish::position::Position;
use stormefish::san::{parse_san, to_san};
use stormefish::types::Move;

/// Standard test positions with their counts at depth 1, 2, 3, ...
/// (https://www.chessprogramming.org/Perft_Results)
const COUNTS: [(&str, &[u64]); 6] = [
    ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        &[20, 400, 8_902, 197_281, 4_865_609]),
    ("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
        &[48, 2_039, 97_862, 4_085_603]),
    ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
        &[14, 191, 2_812, 43_238, 674_624, 11_030_083]),
    ("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
        &[6, 264, 9_467, 422_333, 15_833_292]),
    ("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
        &[44, 1_486, 62_379, 2_103_487]),
    ("r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
        &[46, 2_079, 89_890, 3_894_594]),
];

#[test]
fn perft_counts_are_correct() {
    for (fen, counts) in COUNTS {
        let position: Position = fen.parse().unwrap();
        for (depth, &count) in (1..).zip(counts) {
            assert_eq!(perft(&position, depth), count, "{fen} at depth {depth}");
        }
    }
}

/// The FEN without the en passant field: cozy-chess writes it after every double
/// pawn move, we only do when a capture is legal.
fn without_en_passant(fen: String) -> String {
    let mut fields: Vec<&str> = fen.split(' ').collect();
    fields[3] = "-";
    fields.join(" ")
}

/// Plays random games from every puzzle and perft position on both boards, and
/// compares everything after each move.
#[test]
fn agrees_with_cozy_chess() {
    let mut seed = 1u64;
    let mut random = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 32) as usize % n
    };
    let puzzles = include_str!("../puzzles/lichess.csv").lines().skip(1);
    let fens = puzzles.map(|line| line.split(',').nth(1).unwrap()).chain(COUNTS.map(|c| c.0));
    let (mut positions, mut en_passants) = (0, 0);
    for fen in fens {
        for _ in 0..3 {
            let mut cozy: Board = fen.parse().unwrap();
            let mut ours: Position = fen.parse().unwrap();
            for _ in 0..80 {
                let mut expected = Vec::new();
                let mut en_passant = false;
                let ep_file = cozy.en_passant().map(|file| file as usize);
                cozy.generate_moves(|set| {
                    for mv in set {
                        expected.push((display_uci_move(&cozy, mv).to_string(), mv));
                        en_passant |= set.piece == cozy_chess::Piece::Pawn
                            && mv.from.file() != mv.to.file()
                            && cozy.piece_on(mv.to).is_none()
                            && ep_file == Some(mv.to.file() as usize);
                    }
                    false
                });
                expected.sort_by(|a, b| a.0.cmp(&b.0));
                let mut moves: Vec<String> =
                    ours.legal_moves().iter().map(|mv| mv.to_string()).collect();
                moves.sort();
                let names: Vec<&str> = expected.iter().map(|(name, _)| name.as_str()).collect();
                let fen = ours.to_string();
                assert_eq!(moves, names, "{fen}");
                assert_eq!(without_en_passant(fen.clone()), without_en_passant(cozy.to_string()));
                assert_eq!(ours.en_passant().is_some(), en_passant, "{fen}");
                assert_eq!(ours.checkers().len(), cozy.checkers().len() as usize, "{fen}");
                // Reading the FEN computes everything anew, the hash included.
                assert_eq!(fen.parse::<Position>().unwrap(), ours, "{fen}");
                positions += 1;
                en_passants += en_passant as u32;
                if expected.is_empty() {
                    break;
                }
                let (name, mv) = &expected[random(expected.len())];
                let our_move: Move = name.parse().unwrap();
                let san = to_san(&ours, our_move);
                assert_eq!(san, display_san_move(&cozy, *mv).to_string(), "{fen}");
                assert_eq!(parse_san(&ours, &san), Some(our_move), "{fen}");
                cozy.play_unchecked(*mv);
                ours.play(our_move);
            }
        }
    }
    assert!(positions > 100_000 && en_passants > 100, "{positions} {en_passants}");
}
