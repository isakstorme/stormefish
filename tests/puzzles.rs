//! Checks that the puzzle sample is intact: every solution must be legal.

use cozy_chess::Board;
use cozy_chess::util::parse_uci_move;

#[test]
fn puzzle_solutions_are_legal() {
    let mut count = 0;
    for line in include_str!("../puzzles/lichess.csv").lines().skip(1) {
        let fields: Vec<&str> = line.split(',').collect();
        let [id, fen, moves, _rating, _themes] = fields[..] else { panic!("bad row: {line}") };
        let mut board: Board = fen.parse().unwrap_or_else(|e| panic!("{id}: {e}"));
        // The first move is the opponent's; the solver answers from there.
        assert!(moves.split(' ').count() >= 2, "{id} has no solution");
        for text in moves.split(' ') {
            let mv = parse_uci_move(&board, text).unwrap();
            assert!(board.is_legal(mv), "{id}: {text}");
            board.play(mv);
        }
        count += 1;
    }
    assert_eq!(count, 1000);
}
