use cozy_chess::{
    Board, Move,
    util::{display_uci_move, parse_uci_move},
};

pub fn parse(board: &Board, text: &str) -> Option<Move> {
    let mv = parse_uci_move(board, text).ok()?;
    board.is_legal(mv).then_some(mv)
}

pub fn format(board: &Board, mv: Move) -> String {
    display_uci_move(board, mv).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_castling_round_trip() {
        let board: Board = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1".parse().unwrap();
        for text in ["e1g1", "e1c1"] {
            let mv = parse(&board, text).unwrap();
            assert_eq!(format(&board, mv), text);
        }
    }
}
