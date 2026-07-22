use cozy_chess::{
    BitBoard, Board, Color, Move, Piece, Rank, Square, get_bishop_moves, get_king_moves,
    get_knight_moves, get_pawn_attacks, get_rook_moves,
};

pub const MATE: i32 = 30_000;
pub const VALUE: [i32; 6] = [82, 337, 365, 477, 1025, 0];
const END_VALUE: [i32; 6] = [94, 281, 297, 512, 936, 0];
const PHASE: [i32; 6] = [0, 1, 1, 2, 4, 0];
const PIECES: [Piece; 6] = [
    Piece::Pawn,
    Piece::Knight,
    Piece::Bishop,
    Piece::Rook,
    Piece::Queen,
    Piece::King,
];
const FILES: [u64; 8] = [
    0x0101_0101_0101_0101,
    0x0202_0202_0202_0202,
    0x0404_0404_0404_0404,
    0x0808_0808_0808_0808,
    0x1010_1010_1010_1010,
    0x2020_2020_2020_2020,
    0x4040_4040_4040_4040,
    0x8080_8080_8080_8080,
];

const MG: [[i16; 64]; 6] = [
    [
        0, 0, 0, 0, 0, 0, 0, 0, 98, 134, 61, 95, 68, 126, 34, -11, -6, 7, 26, 31, 65, 56, 25, -20,
        -14, 13, 6, 21, 23, 12, 17, -23, -27, -2, -5, 12, 17, 6, 10, -25, -26, -4, -4, -10, 3, 3,
        33, -12, -35, -1, -20, -23, -15, 24, 38, -22, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        -167, -89, -34, -49, 61, -97, -15, -107, -73, -41, 72, 36, 23, 62, 7, -17, -47, 60, 37, 65,
        84, 129, 73, 44, -9, 17, 19, 53, 37, 69, 18, 22, -13, 4, 16, 13, 28, 19, 21, -8, -23, -9,
        12, 10, 19, 17, 25, -16, -29, -53, -12, -3, -1, 18, -14, -19, -105, -21, -58, -33, -17,
        -28, -19, -23,
    ],
    [
        -29, 4, -82, -37, -25, -42, 7, -8, -26, 16, -18, -13, 30, 59, 18, -47, -16, 37, 43, 40, 35,
        50, 37, -2, -4, 5, 19, 50, 37, 37, 7, -2, -6, 13, 13, 26, 34, 12, 10, 4, 0, 15, 15, 15, 14,
        27, 18, 10, 4, 15, 16, 0, 7, 21, 33, 1, -33, -3, -14, -21, -13, -12, -39, -21,
    ],
    [
        32, 42, 32, 51, 63, 9, 31, 43, 27, 32, 58, 62, 80, 67, 26, 44, -5, 19, 26, 36, 17, 45, 61,
        16, -24, -11, 7, 26, 24, 35, -8, -20, -36, -26, -12, -1, 9, -7, 6, -23, -45, -25, -16, -17,
        3, 0, -5, -33, -44, -16, -20, -9, -1, 11, -6, -71, -19, -13, 1, 17, 16, 7, -37, -26,
    ],
    [
        -28, 0, 29, 12, 59, 44, 43, 45, -24, -39, -5, 1, -16, 57, 28, 54, -13, -17, 7, 8, 29, 56,
        47, 57, -27, -27, -16, -16, -1, 17, -2, 1, -9, -26, -9, -10, -2, -4, 3, -3, -14, 2, -11,
        -2, -5, 2, 14, 5, -35, -8, 11, 2, 8, 15, -3, 1, -1, -18, -9, 10, -15, -25, -31, -50,
    ],
    [
        -65, 23, 16, -15, -56, -34, 2, 13, 29, -1, -20, -7, -8, -4, -38, -29, -9, 24, 2, -16, -20,
        6, 22, -22, -17, -20, -12, -27, -30, -25, -14, -36, -49, -1, -27, -39, -46, -44, -33, -51,
        -14, -14, -22, -46, -44, -30, -15, -27, 1, 7, -8, -64, -43, -16, 9, 8, -15, 36, 12, -54, 8,
        -28, 24, 14,
    ],
];

const EG: [[i16; 64]; 6] = [
    [
        0, 0, 0, 0, 0, 0, 0, 0, 178, 173, 158, 134, 147, 132, 165, 187, 94, 100, 85, 67, 56, 53,
        82, 84, 32, 24, 13, 5, -2, 4, 17, 17, 13, 9, -3, -7, -7, -8, 3, -1, 4, 7, -6, 1, 0, -5, -1,
        -8, 13, 8, 8, 10, 13, 0, 2, -7, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        -58, -38, -13, -28, -31, -27, -63, -99, -25, -8, -25, -2, -9, -25, -24, -52, -24, -20, 10,
        9, -1, -9, -19, -41, -17, 3, 22, 22, 22, 11, 8, -18, -18, -6, 16, 25, 16, 17, 4, -18, -23,
        -3, -1, 15, 10, -3, -20, -22, -42, -20, -10, -5, -2, -20, -23, -44, -29, -51, -23, -15,
        -22, -18, -50, -64,
    ],
    [
        -14, -21, -11, -8, -7, -9, -17, -24, -8, -4, 7, -12, -3, -13, -4, -14, 2, -8, 0, -1, -2, 6,
        0, 4, -3, 9, 12, 9, 14, 10, 3, 2, -6, 3, 13, 19, 7, 10, -3, -9, -12, -3, 8, 10, 13, 3, -7,
        -15, -14, -18, -7, -1, 4, -9, -15, -27, -23, -9, -23, -5, -9, -16, -5, -17,
    ],
    [
        13, 10, 18, 15, 12, 12, 8, 5, 11, 13, 13, 11, -3, 3, 8, 3, 7, 7, 7, 5, 4, -3, -5, -3, 4, 3,
        13, 1, 2, 1, -1, 2, 3, 5, 8, 4, -5, -6, -8, -11, -4, 0, -5, -1, -7, -12, -8, -16, -6, -6,
        0, 2, -9, -9, -11, -3, -9, 2, 3, -1, -5, -13, 4, -20,
    ],
    [
        -9, 22, 22, 27, 27, 19, 10, 20, -17, 20, 32, 41, 58, 25, 30, 0, -20, 6, 9, 49, 47, 35, 19,
        9, 3, 22, 24, 45, 57, 40, 57, 36, -18, 28, 19, 47, 31, 34, 39, 23, -16, -27, 15, 6, 9, 17,
        10, 5, -22, -23, -30, -16, -16, -23, -36, -32, -33, -28, -22, -43, -5, -32, -20, -41,
    ],
    [
        -74, -35, -18, -18, -11, 15, 4, -17, -12, 17, 14, 17, 17, 38, 23, 11, 10, 17, 23, 15, 20,
        45, 44, 13, -8, 22, 24, 27, 26, 33, 26, 3, -18, -4, 21, 24, 27, 23, 9, -11, -19, -3, 11,
        21, 23, 16, 7, -9, -27, -11, 4, 13, 14, 4, -5, -17, -53, -34, -21, -11, -28, -14, -24, -43,
    ],
];

#[inline]
fn attacks(board: &Board, piece: Piece, square: Square) -> u64 {
    let occupied = board.occupied();
    match piece {
        Piece::Knight => get_knight_moves(square).0,
        Piece::Bishop => get_bishop_moves(square, occupied).0,
        Piece::Rook => get_rook_moves(square, occupied).0,
        Piece::Queen => (get_bishop_moves(square, occupied) | get_rook_moves(square, occupied)).0,
        Piece::King => get_king_moves(square).0,
        Piece::Pawn => get_pawn_attacks(square, board.color_on(square).unwrap()).0,
    }
}

#[inline]
fn relative_rank(square: Square, color: Color) -> usize {
    let rank = square.rank() as usize;
    if color == Color::White {
        rank
    } else {
        7 - rank
    }
}

pub fn insufficient(board: &Board) -> bool {
    if !(board.pieces(Piece::Pawn) | board.pieces(Piece::Rook) | board.pieces(Piece::Queen))
        .is_empty()
    {
        return false;
    }
    let knights = board.pieces(Piece::Knight);
    let bishops = board.pieces(Piece::Bishop);
    (knights | bishops).len() <= 1
        || knights.is_empty()
            && ((bishops & BitBoard::LIGHT_SQUARES).is_empty()
                || (bishops & BitBoard::DARK_SQUARES).is_empty())
}

pub fn evaluate(board: &Board) -> i32 {
    let mut middle = 0;
    let mut end = 0;
    let mut phase = 0;
    for color in [Color::White, Color::Black] {
        let sign = if color == Color::White { 1 } else { -1 };
        let own = board.colors(color).0;
        let pawns = board.colored_pieces(color, Piece::Pawn).0;
        let enemy_pawns = board.colored_pieces(!color, Piece::Pawn).0;
        let mut pawn_attacks = 0u64;
        for square in board.colored_pieces(color, Piece::Pawn) {
            pawn_attacks |= get_pawn_attacks(square, color).0;
        }
        let mut enemy_pawn_attacks = 0u64;
        for square in board.colored_pieces(!color, Piece::Pawn) {
            enemy_pawn_attacks |= get_pawn_attacks(square, !color).0;
        }

        for (index, piece) in PIECES.into_iter().enumerate() {
            let pieces = board.colored_pieces(color, piece);
            phase += pieces.len() as i32 * PHASE[index];
            for square in pieces {
                let table_square = if color == Color::White {
                    square.flip_rank()
                } else {
                    square
                };
                middle += sign * (VALUE[index] + MG[index][table_square as usize] as i32);
                end += sign * (END_VALUE[index] + EG[index][table_square as usize] as i32);
                if matches!(
                    piece,
                    Piece::Knight | Piece::Bishop | Piece::Rook | Piece::Queen
                ) {
                    let mobility = (attacks(board, piece, square) & !own).count_ones() as i32;
                    let weight = match piece {
                        Piece::Knight | Piece::Bishop => 4,
                        Piece::Rook => 2,
                        _ => 1,
                    };
                    middle += sign * mobility * weight;
                    end += sign * mobility * (weight + 1);
                }
                if piece == Piece::Knight
                    && relative_rank(square, color) >= 3
                    && pawn_attacks & square.bitboard().0 != 0
                    && enemy_pawn_attacks & square.bitboard().0 == 0
                {
                    middle += sign * 20;
                    end += sign * 8;
                }
                if piece == Piece::Rook {
                    let file = square.file() as usize;
                    if pawns & FILES[file] == 0 {
                        middle += sign
                            * if enemy_pawns & FILES[file] == 0 {
                                20
                            } else {
                                10
                            };
                    }
                    if relative_rank(square, color) == 6 {
                        middle += sign * 14;
                        end += sign * 20;
                    }
                }
            }
        }

        if board.colored_pieces(color, Piece::Bishop).len() >= 2 {
            middle += sign * 30;
            end += sign * 45;
        }

        for file in 0..8 {
            let count = (pawns & FILES[file]).count_ones() as i32;
            if count > 1 {
                middle -= sign * 12 * (count - 1);
                end -= sign * 18 * (count - 1);
            }
            let neighbors = (if file > 0 { FILES[file - 1] } else { 0 })
                | (if file < 7 { FILES[file + 1] } else { 0 });
            if count > 0 && pawns & neighbors == 0 {
                middle -= sign * 10;
                end -= sign * 15;
            }
        }

        for square in board.colored_pieces(color, Piece::Pawn) {
            let file = square.file() as usize;
            let rank = square.rank() as usize;
            let files = FILES[file]
                | if file > 0 { FILES[file - 1] } else { 0 }
                | if file < 7 { FILES[file + 1] } else { 0 };
            let ahead = if color == Color::White {
                if rank == 7 {
                    0
                } else {
                    u64::MAX << ((rank + 1) * 8)
                }
            } else if rank == 0 {
                0
            } else {
                (1u64 << (rank * 8)) - 1
            };
            if enemy_pawns & files & ahead == 0 {
                let r = relative_rank(square, color) as i32;
                middle += sign * r * r * 3;
                end += sign * r * r * 7;
            }
            if pawn_attacks & square.bitboard().0 != 0 {
                middle += sign * 8;
                end += sign * 12;
            }
        }

        let king = board.king(color);
        let king_file = king.file() as usize;
        let king_rank = king.rank() as i8;
        if relative_rank(king, color) == 0 && matches!(king_file, 2 | 6) {
            middle += sign * 18;
        }
        let shield_rank = king_rank + if color == Color::White { 1 } else { -1 };
        if (0..8).contains(&shield_rank) {
            for file in king_file.saturating_sub(1)..=(king_file + 1).min(7) {
                let bit = 1u64 << (shield_rank as usize * 8 + file);
                middle += sign * if pawns & bit != 0 { 8 } else { -6 };
            }
        }
        for (file, mask) in FILES
            .iter()
            .enumerate()
            .take((king_file + 1).min(7) + 1)
            .skip(king_file.saturating_sub(1))
        {
            if pawns & mask == 0 {
                middle -= sign * if file == king_file { 12 } else { 8 };
            }
        }

        let ring = get_king_moves(king).0 | king.bitboard().0;
        let mut pressure = 0;
        for (piece, weight) in [
            (Piece::Knight, 2),
            (Piece::Bishop, 2),
            (Piece::Rook, 3),
            (Piece::Queen, 5),
        ] {
            for square in board.colored_pieces(!color, piece) {
                pressure += (attacks(board, piece, square) & ring).count_ones() as i32 * weight;
            }
        }
        middle -= sign * pressure * 3;
    }

    let phase = phase.min(24);
    let white_score = (middle * phase + end * (24 - phase)) / 24;
    (if board.side_to_move() == Color::White {
        white_score
    } else {
        -white_score
    }) + 10
}

pub fn captured_piece(board: &Board, mv: cozy_chess::Move) -> Option<Piece> {
    match board.piece_on(mv.to) {
        Some(piece) if board.color_on(mv.to) != Some(board.side_to_move()) => Some(piece),
        Some(_) => None,
        None => (board.piece_on(mv.from) == Some(Piece::Pawn) && mv.from.file() != mv.to.file())
            .then_some(Piece::Pawn),
    }
}

pub fn repetition_hash(board: &Board) -> u64 {
    if let Some(file) = board.en_passant() {
        let target = Square::new(file, Rank::Sixth.relative_to(board.side_to_move()));
        for from in get_pawn_attacks(target, !board.side_to_move()) {
            if board.is_legal(Move {
                from,
                to: target,
                promotion: None,
            }) {
                return board.hash();
            }
        }
    }
    board.hash_without_ep()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starting_position_is_balanced() {
        assert_eq!(evaluate(&Board::default()), 10);
    }

    #[test]
    fn bare_kings_are_insufficient() {
        let board: Board = "8/8/8/8/8/3k4/8/3K4 w - - 0 1".parse().unwrap();
        assert!(insufficient(&board));
    }

    #[test]
    fn same_color_bishops_are_insufficient() {
        let board: Board = "8/8/8/8/8/2b5/8/2B1K2k w - - 0 1".parse().unwrap();
        assert!(insufficient(&board));
    }

    #[test]
    fn castling_is_not_a_capture() {
        let board: Board = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1".parse().unwrap();
        let castle = crate::uci_move::parse(&board, "e1g1").unwrap();
        assert_eq!(captured_piece(&board, castle), None);
    }

    #[test]
    fn repetition_hash_ignores_only_inert_en_passant() {
        let inert: Board = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1"
            .parse()
            .unwrap();
        let no_ep: Board = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 4 3"
            .parse()
            .unwrap();
        assert_eq!(repetition_hash(&inert), repetition_hash(&no_ep));

        let legal: Board = "rnbqkb1r/ppp1pppp/5n2/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3"
            .parse()
            .unwrap();
        let removed: Board = "rnbqkb1r/ppp1pppp/5n2/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq - 4 5"
            .parse()
            .unwrap();
        assert_ne!(repetition_hash(&legal), repetition_hash(&removed));
    }
}
