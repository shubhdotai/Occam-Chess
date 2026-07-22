use std::io::{self, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use arrayvec::ArrayVec;
use cozy_chess::{Board, Color, GameStatus, Move, Piece, Square};

use crate::eval::{MATE, VALUE, captured_piece, evaluate, insufficient, repetition_hash};

const MAX_PLY: usize = 128;
const INF: i32 = 32_000;
const EXACT: u8 = 0;
const LOWER: u8 = 1;
const UPPER: u8 = 2;
type MoveList = ArrayVec<Move, 256>;

#[derive(Clone, Copy)]
struct Entry {
    depth: i32,
    score: i32,
    flag: u8,
    mv: Option<Move>,
    age: u8,
}

struct Slot {
    signature: AtomicU64,
    data: AtomicU64,
}

pub struct Table {
    slots: Box<[Slot]>,
    mask: usize,
}

impl Table {
    pub fn new(megabytes: usize) -> Self {
        let wanted = (megabytes.max(1) * 1024 * 1024 / std::mem::size_of::<Slot>()).max(1);
        let size = 1usize << (usize::BITS - 1 - wanted.leading_zeros());
        let slots = (0..size)
            .map(|_| Slot {
                signature: AtomicU64::new(0),
                data: AtomicU64::new(0),
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            slots,
            mask: size - 1,
        }
    }

    fn probe(&self, hash: u64, ply: usize) -> Option<Entry> {
        let slot = &self.slots[hash as usize & self.mask];
        let signature = slot.signature.load(Ordering::Acquire);
        let data = slot.data.load(Ordering::Relaxed);
        if signature ^ data != hash || data == 0 {
            return None;
        }
        let raw_score = ((data >> 16) as u16) as i16 as i32;
        Some(Entry {
            mv: decode_move(data as u16),
            score: score_from_table(raw_score, ply),
            depth: ((data >> 32) & 0xff) as i32,
            flag: ((data >> 40) & 3) as u8,
            age: ((data >> 42) & 0xff) as u8,
        })
    }

    fn store(&self, hash: u64, entry: Entry, ply: usize) {
        let slot = &self.slots[hash as usize & self.mask];
        let old = self.probe(hash, ply);
        if old.is_some_and(|old| {
            old.age == entry.age && old.depth > entry.depth + 2 && entry.flag != EXACT
        }) {
            return;
        }
        let data = encode_move(entry.mv) as u64
            | ((score_to_table(entry.score, ply) as i16 as u16 as u64) << 16)
            | ((entry.depth.clamp(0, 255) as u64) << 32)
            | ((entry.flag as u64) << 40)
            | ((entry.age as u64) << 42);
        slot.data.store(data, Ordering::Relaxed);
        slot.signature.store(hash ^ data, Ordering::Release);
    }

    pub fn clear(&self) {
        for slot in &self.slots {
            slot.signature.store(0, Ordering::Relaxed);
            slot.data.store(0, Ordering::Relaxed);
        }
    }

    fn hashfull(&self, age: u8) -> usize {
        self.slots
            .iter()
            .take(1000)
            .filter(|slot| {
                let data = slot.data.load(Ordering::Relaxed);
                data != 0 && ((data >> 42) & 0xff) as u8 == age
            })
            .count()
    }
}

fn encode_move(mv: Option<Move>) -> u16 {
    let Some(mv) = mv else { return 0 };
    let promotion = match mv.promotion {
        None => 0,
        Some(Piece::Knight) => 1,
        Some(Piece::Bishop) => 2,
        Some(Piece::Rook) => 3,
        Some(Piece::Queen) => 4,
        _ => 0,
    };
    mv.from as u16 | ((mv.to as u16) << 6) | (promotion << 12)
}

fn decode_move(raw: u16) -> Option<Move> {
    if raw == 0 {
        return None;
    }
    Some(Move {
        from: Square::index((raw & 63) as usize),
        to: Square::index(((raw >> 6) & 63) as usize),
        promotion: match (raw >> 12) & 7 {
            1 => Some(Piece::Knight),
            2 => Some(Piece::Bishop),
            3 => Some(Piece::Rook),
            4 => Some(Piece::Queen),
            _ => None,
        },
    })
}

#[inline]
fn score_to_table(score: i32, ply: usize) -> i32 {
    if score > MATE - 1000 {
        score + ply as i32
    } else if score < -MATE + 1000 {
        score - ply as i32
    } else {
        score
    }
}

#[inline]
fn score_from_table(score: i32, ply: usize) -> i32 {
    if score > MATE - 1000 {
        score - ply as i32
    } else if score < -MATE + 1000 {
        score + ply as i32
    } else {
        score
    }
}

#[inline]
fn tt_hash(board: &Board) -> u64 {
    board.hash() ^ (board.halfmove_clock() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

fn legal_moves(board: &Board, tactical_only: bool) -> MoveList {
    let mut list = MoveList::new();
    board.generate_moves(|moves| {
        for mv in moves {
            if !tactical_only || captured_piece(board, mv).is_some() || mv.promotion.is_some() {
                list.push(mv);
            }
        }
        false
    });
    list
}

fn has_legal_move(board: &Board) -> bool {
    let mut found = false;
    board.generate_moves(|moves| {
        found = moves.into_iter().next().is_some();
        found
    });
    found
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub deadline: Instant,
    pub max_depth: i32,
    pub max_nodes: u64,
    pub infinite: bool,
}

#[derive(Clone, Copy)]
pub struct SearchResult {
    pub best: Option<Move>,
    pub score: i32,
    pub depth: i32,
    pub nodes: u64,
}

pub struct Search {
    tt: Arc<Table>,
    stop: Arc<AtomicBool>,
    deadline: Instant,
    max_nodes: u64,
    start: Instant,
    age: u8,
    worker: u64,
    emit_info: bool,
    nodes: u64,
    history: Vec<u64>,
    quiet_history: Vec<i32>,
    capture_history: Vec<i16>,
    killers: [[Option<Move>; 2]; MAX_PLY],
    root_moves: Option<Vec<Move>>,
    root_best: Option<Move>,
}

struct SearchConfig {
    tt: Arc<Table>,
    stop: Arc<AtomicBool>,
    limits: Limits,
    history: Vec<u64>,
    age: u8,
    worker: usize,
    emit_info: bool,
    root_moves: Option<Vec<Move>>,
}

impl Search {
    fn new(config: SearchConfig) -> Self {
        Self {
            tt: config.tt,
            stop: config.stop,
            deadline: config.limits.deadline,
            max_nodes: config.limits.max_nodes,
            start: Instant::now(),
            age: config.age,
            worker: config.worker as u64,
            emit_info: config.emit_info,
            nodes: 0,
            history: config.history,
            quiet_history: vec![0; 2 * 64 * 64],
            capture_history: vec![0; 2 * 64 * 64 * 6],
            killers: [[None; 2]; MAX_PLY],
            root_moves: config.root_moves,
            root_best: None,
        }
    }

    #[inline]
    fn tick(&mut self) -> Result<(), ()> {
        self.nodes += 1;
        if self.nodes >= self.max_nodes
            || (self.nodes == 1 || self.nodes & 63 == 0)
                && (self.stop.load(Ordering::Relaxed) || Instant::now() >= self.deadline)
        {
            Err(())
        } else {
            Ok(())
        }
    }

    #[inline]
    fn is_repetition(&self, hash: u64) -> bool {
        self.history
            .iter()
            .filter(|&&seen| seen == hash)
            .take(3)
            .count()
            >= 3
    }

    #[inline]
    fn quiet_index(color: Color, mv: Move) -> usize {
        color as usize * 4096 + mv.from as usize * 64 + mv.to as usize
    }

    #[inline]
    fn capture_index(color: Color, mv: Move, victim: Piece) -> usize {
        color as usize * 24576 + mv.from as usize * 384 + mv.to as usize * 6 + victim as usize
    }

    fn move_score(&self, board: &Board, mv: Move, tt_move: Option<Move>, ply: usize) -> i32 {
        if Some(mv) == tt_move {
            return 1_000_000;
        }
        if let Some(victim) = captured_piece(board, mv) {
            let attacker = board.piece_on(mv.from).unwrap();
            return 100_000 + VALUE[victim as usize] * 10 - VALUE[attacker as usize]
                + self.capture_history[Self::capture_index(board.side_to_move(), mv, victim)]
                    as i32
                + mv.promotion.map_or(0, |piece| VALUE[piece as usize]);
        }
        if let Some(piece) = mv.promotion {
            return 90_000 + VALUE[piece as usize];
        }
        if ply < MAX_PLY && self.killers[ply].contains(&Some(mv)) {
            return 80_000;
        }
        let base = self.quiet_history[Self::quiet_index(board.side_to_move(), mv)];
        let castle = (board.piece_on(mv.from) == Some(Piece::King)
            && board.piece_on(mv.to) == Some(Piece::Rook)
            && board.color_on(mv.from) == board.color_on(mv.to)) as i32
            * 10_000;
        let noise = if self.worker == 0 {
            0
        } else {
            ((encode_move(Some(mv)) as u64).wrapping_mul(0x9e37_79b9) ^ self.worker) as i32 & 15
        };
        base + castle + noise
    }

    fn ordered(
        &self,
        board: &Board,
        moves: MoveList,
        tt_move: Option<Move>,
        ply: usize,
    ) -> MoveList {
        let mut scored = ArrayVec::<(Move, i32), 256>::new();
        for mv in moves {
            scored.push((mv, self.move_score(board, mv, tt_move, ply)));
        }
        scored.sort_unstable_by_key(|item| std::cmp::Reverse(item.1));
        scored.into_iter().map(|(mv, _)| mv).collect()
    }

    fn see_reply(board: &Board, target: Square, depth: usize) -> i32 {
        if depth >= 16 {
            return 0;
        }
        let mut best: Option<(Move, i32)> = None;
        board.generate_moves(|moves| {
            for mv in moves {
                if mv.to == target && captured_piece(board, mv).is_some() {
                    let attacker = VALUE[board.piece_on(mv.from).unwrap() as usize];
                    if best.is_none_or(|(_, value)| attacker < value) {
                        best = Some((mv, attacker));
                    }
                }
            }
            false
        });
        let Some((mv, _)) = best else { return 0 };
        let captured = captured_piece(board, mv).unwrap();
        let promotion = mv.promotion.map_or(0, |piece| {
            VALUE[piece as usize] - VALUE[Piece::Pawn as usize]
        });
        let mut child = board.clone();
        child.play_unchecked(mv);
        (VALUE[captured as usize] + promotion - Self::see_reply(&child, target, depth + 1)).max(0)
    }

    fn see(board: &Board, mv: Move) -> i32 {
        let Some(captured) = captured_piece(board, mv) else {
            return 0;
        };
        let promotion = mv.promotion.map_or(0, |piece| {
            VALUE[piece as usize] - VALUE[Piece::Pawn as usize]
        });
        let mut child = board.clone();
        child.play_unchecked(mv);
        VALUE[captured as usize] + promotion - Self::see_reply(&child, mv.to, 0)
    }

    fn terminal(&self, board: &Board, ply: usize) -> Option<i32> {
        if board.halfmove_clock() >= 100 {
            return Some(if board.status() == GameStatus::Won {
                -MATE + ply as i32
            } else {
                0
            });
        }
        (insufficient(board) || self.is_repetition(repetition_hash(board))).then_some(0)
    }

    fn quiescence(
        &mut self,
        board: &Board,
        mut alpha: i32,
        beta: i32,
        ply: usize,
        qply: usize,
    ) -> Result<i32, ()> {
        self.tick()?;
        if let Some(score) = self.terminal(board, ply) {
            return Ok(score);
        }
        let checked = !board.checkers().is_empty();
        if ply >= MAX_PLY - 1 {
            return Ok(if has_legal_move(board) {
                evaluate(board)
            } else if checked {
                -MATE + ply as i32
            } else {
                0
            });
        }
        let stand = evaluate(board);
        if !checked {
            if stand >= beta {
                return Ok(if has_legal_move(board) { stand } else { 0 });
            }
            alpha = alpha.max(stand);
            if qply >= 16 {
                return Ok(if has_legal_move(board) { alpha } else { 0 });
            }
        }
        let mut moves = legal_moves(board, false);
        if moves.is_empty() {
            return Ok(if checked { -MATE + ply as i32 } else { 0 });
        }
        if !checked {
            moves.retain(|mv| captured_piece(board, *mv).is_some() || mv.promotion.is_some());
        }
        let moves = self.ordered(board, moves, None, ply);
        for mv in moves {
            let victim = captured_piece(board, mv);
            let attacker = board.piece_on(mv.from).unwrap();
            let mut child = board.clone();
            child.play_unchecked(mv);
            let gives_check = !child.checkers().is_empty();
            if !checked && mv.promotion.is_none() && !gives_check {
                let value = victim.map_or(0, |piece| VALUE[piece as usize]);
                if stand + value + 150 < alpha
                    || victim.is_some_and(|piece| {
                        VALUE[attacker as usize] > VALUE[piece as usize] + 80
                            && Self::see(board, mv) < -80
                    })
                {
                    continue;
                }
            }
            self.history.push(repetition_hash(&child));
            let result = self.quiescence(&child, -beta, -alpha, ply + 1, qply + 1);
            self.history.pop();
            let score = -result?;
            if score >= beta {
                return Ok(score);
            }
            alpha = alpha.max(score);
        }
        Ok(alpha)
    }

    fn negamax(
        &mut self,
        board: &Board,
        mut depth: i32,
        mut alpha: i32,
        mut beta: i32,
        ply: usize,
        null_ok: bool,
    ) -> Result<i32, ()> {
        self.tick()?;
        if let Some(score) = self.terminal(board, ply) {
            return Ok(score);
        }
        let checked = !board.checkers().is_empty();
        if ply >= MAX_PLY - 1 {
            return Ok(if has_legal_move(board) {
                evaluate(board)
            } else if checked {
                -MATE + ply as i32
            } else {
                0
            });
        }
        if checked {
            depth += 1;
        }
        if depth <= 0 {
            return self.quiescence(board, alpha, beta, ply, 0);
        }

        alpha = alpha.max(-MATE + ply as i32);
        beta = beta.min(MATE - ply as i32 - 1);
        if alpha >= beta {
            return Ok(alpha);
        }
        let alpha_original = alpha;
        let beta_original = beta;
        let hash = tt_hash(board);
        let restricted_root = ply == 0 && self.root_moves.is_some();
        let entry = (!restricted_root)
            .then(|| self.tt.probe(hash, ply))
            .flatten();
        let mut tt_move = entry.and_then(|item| item.mv);
        if let Some(item) = entry.filter(|item| item.depth >= depth) {
            match item.flag {
                EXACT => return Ok(item.score),
                LOWER => alpha = alpha.max(item.score),
                UPPER => beta = beta.min(item.score),
                _ => {}
            }
            if alpha >= beta {
                return Ok(item.score);
            }
        }

        if tt_move.is_none() && depth >= 6 && !checked && !restricted_root {
            let _ = self.negamax(board, depth - 2, alpha, beta, ply, null_ok)?;
            tt_move = self.tt.probe(hash, ply).and_then(|item| item.mv);
        }

        let mut moves = legal_moves(board, false);
        if ply == 0
            && let Some(allowed) = &self.root_moves
        {
            moves.retain(|mv| allowed.contains(mv));
        }
        if moves.is_empty() {
            return Ok(if checked { -MATE + ply as i32 } else { 0 });
        }

        let pv = beta - alpha > 1;
        let static_eval = if checked { None } else { Some(evaluate(board)) };
        if let Some(value) = static_eval {
            if !pv
                && depth <= 3
                && value >= beta + [0, 85, 150, 235][depth as usize]
                && beta < MATE - 1000
            {
                return Ok(value);
            }
            if !pv
                && depth <= 2
                && value + [0, 250, 380][depth as usize] <= alpha
                && alpha > -MATE + 1000
            {
                return self.quiescence(board, alpha, beta, ply, 0);
            }
        }

        let non_pawn_material = !(board.colors(board.side_to_move())
            - board.pieces(Piece::Pawn)
            - board.pieces(Piece::King))
        .is_empty();
        if null_ok
            && !pv
            && depth >= 3
            && !checked
            && non_pawn_material
            && let Some(child) = board.null_move()
        {
            let reduction = 2 + depth / 3;
            let history = std::mem::replace(&mut self.history, vec![repetition_hash(&child)]);
            let result = self.negamax(
                &child,
                depth - 1 - reduction,
                -beta,
                -beta + 1,
                ply + 1,
                false,
            );
            self.history = history;
            let score = -result?;
            if score >= beta {
                return Ok(score);
            }
        }

        let moves = self.ordered(board, moves, tt_move, ply);
        let mut best = -INF;
        let mut best_move = None;
        let mut searched = 0usize;
        let mut quiets = MoveList::new();
        let mut captures = ArrayVec::<(Move, Piece), 256>::new();

        for mv in moves {
            let victim = captured_piece(board, mv);
            let quiet = victim.is_none() && mv.promotion.is_none();
            let mut child = board.clone();
            child.play_unchecked(mv);
            let gives_check = !child.checkers().is_empty();
            let quiet_number = quiets.len() + 1;
            if searched > 0 && quiet && !checked && !gives_check && !pv {
                if depth <= 3
                    && static_eval
                        .is_some_and(|value| value + [0, 100, 170, 260][depth as usize] <= alpha)
                {
                    continue;
                }
                if depth <= 3 && quiet_number > [0, 9, 14, 22][depth as usize] {
                    continue;
                }
            }
            if quiet {
                quiets.push(mv);
            }
            if let Some(piece) = victim {
                captures.push((mv, piece));
            }

            let mut reduction = 0;
            if searched >= 3 && depth >= 3 && quiet && !checked && !gives_check {
                reduction = 1
                    + i32::from(depth >= 5 && searched >= 6)
                    + i32::from(depth >= 7 && searched >= 12);
                let history = self.quiet_history[Self::quiet_index(board.side_to_move(), mv)];
                if history > 4000 {
                    reduction -= 1;
                }
                reduction = reduction.clamp(1, depth - 2);
            }

            self.history.push(repetition_hash(&child));
            let next_depth = depth - 1;
            let result = (|| -> Result<i32, ()> {
                if searched == 0 {
                    return Ok(-self.negamax(&child, next_depth, -beta, -alpha, ply + 1, true)?);
                }
                let mut score = -self.negamax(
                    &child,
                    next_depth - reduction,
                    -alpha - 1,
                    -alpha,
                    ply + 1,
                    true,
                )?;
                if score > alpha && reduction > 0 {
                    score = -self.negamax(&child, next_depth, -alpha - 1, -alpha, ply + 1, true)?;
                }
                if score > alpha && score < beta {
                    score = -self.negamax(&child, next_depth, -beta, -alpha, ply + 1, true)?;
                }
                Ok(score)
            })();
            self.history.pop();
            let score = result?;
            searched += 1;

            if score > best {
                best = score;
                best_move = Some(mv);
            }
            alpha = alpha.max(score);
            if alpha >= beta {
                let bonus = (depth * depth).min(2000);
                if quiet {
                    self.killers[ply] = [Some(mv), self.killers[ply][0]];
                    let index = Self::quiet_index(board.side_to_move(), mv);
                    self.quiet_history[index] = (self.quiet_history[index] + bonus).min(32_000);
                    for old in quiets.iter().copied().filter(|&old| old != mv) {
                        let index = Self::quiet_index(board.side_to_move(), old);
                        self.quiet_history[index] =
                            (self.quiet_history[index] - bonus).max(-32_000);
                    }
                } else if let Some(victim) = victim {
                    let index = Self::capture_index(board.side_to_move(), mv, victim);
                    self.capture_history[index] =
                        (self.capture_history[index] as i32 + bonus).min(16_000) as i16;
                    for (old, old_victim) in captures.iter().copied().filter(|(old, _)| *old != mv)
                    {
                        let index = Self::capture_index(board.side_to_move(), old, old_victim);
                        self.capture_history[index] =
                            (self.capture_history[index] as i32 - bonus).max(-16_000) as i16;
                    }
                }
                break;
            }
        }

        let flag = if best <= alpha_original {
            UPPER
        } else if best >= beta_original {
            LOWER
        } else {
            EXACT
        };
        if ply == 0 {
            self.root_best = best_move;
        }
        if !restricted_root {
            self.tt.store(
                hash,
                Entry {
                    depth,
                    score: best,
                    flag,
                    mv: best_move,
                    age: self.age,
                },
                ply,
            );
        }
        Ok(best)
    }

    fn pv(&self, board: &Board, depth: i32) -> String {
        let mut board = board.clone();
        let mut line = Vec::new();
        for ply in 0..depth.max(1) as usize {
            let Some(mv) = (ply == 0).then_some(self.root_best).flatten().or_else(|| {
                self.tt
                    .probe(tt_hash(&board), ply)
                    .and_then(|entry| entry.mv)
            }) else {
                break;
            };
            if !board.is_legal(mv) {
                break;
            }
            line.push(crate::uci_move::format(&board, mv));
            board.play_unchecked(mv);
        }
        line.join(" ")
    }

    fn info(&self, board: &Board, depth: i32, score: i32) {
        if !self.emit_info {
            return;
        }
        let elapsed = self.start.elapsed();
        let millis = elapsed.as_millis().max(1);
        let nps = self.nodes as u128 * 1000 / millis;
        let score_text = if score.abs() > MATE - 1000 {
            let mate = (MATE - score.abs() + 1) / 2;
            format!("mate {}", if score > 0 { mate } else { -mate })
        } else {
            format!("cp {score}")
        };
        println!(
            "info depth {depth} score {score_text} nodes {} nps {nps} time {millis} hashfull {} pv {}",
            self.nodes,
            self.tt.hashfull(self.age),
            self.pv(board, depth)
        );
        io::stdout().flush().unwrap();
    }

    pub fn run(mut self, board: &Board, limits: Limits) -> SearchResult {
        let mut legal = legal_moves(board, false);
        if let Some(allowed) = &self.root_moves {
            legal.retain(|mv| allowed.contains(mv));
        }
        let mut result = SearchResult {
            best: legal.first().copied(),
            score: 0,
            depth: 0,
            nodes: 0,
        };
        if legal.is_empty() {
            while limits.infinite && !self.stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            return result;
        }
        let mut previous = 0;
        for depth in 1..=limits.max_depth {
            if self.stop.load(Ordering::Relaxed)
                || self.nodes >= self.max_nodes
                || Instant::now() >= self.deadline
            {
                break;
            }
            self.root_best = None;
            let mut window = if depth >= 5 { 35 } else { INF };
            let completed = loop {
                let alpha = (-INF).max(previous - window);
                let beta = INF.min(previous + window);
                match self.negamax(board, depth, alpha, beta, 0, true) {
                    Ok(score) if (score <= alpha || score >= beta) && window < INF => {
                        window = (window * 2).min(INF);
                    }
                    value => break value,
                }
            };
            let Ok(score) = completed else { break };
            let best = self.root_best.or_else(|| {
                self.tt
                    .probe(tt_hash(board), 0)
                    .and_then(|entry| entry.mv)
                    .filter(|&mv| board.is_legal(mv))
            });
            if best.is_some() {
                result.best = best;
            }
            result.score = score;
            result.depth = depth;
            previous = score;
            self.info(board, depth, score);
            if !limits.infinite && score.abs() > MATE - 1000 || Instant::now() >= self.deadline {
                break;
            }
        }
        while limits.infinite && !self.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(1));
        }
        result.nodes = self.nodes;
        result
    }
}

pub struct SearchRequest {
    pub board: Board,
    pub history: Vec<u64>,
    pub tt: Arc<Table>,
    pub stop: Arc<AtomicBool>,
    pub limits: Limits,
    pub age: u8,
    pub threads: usize,
    pub root_moves: Option<Vec<Move>>,
}

pub fn search_parallel(request: SearchRequest) -> SearchResult {
    let threads = request.threads.max(1);
    let mut results = Vec::with_capacity(threads);
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(threads);
        for worker in 0..threads {
            let worker_limits = Limits {
                max_nodes: (request.limits.max_nodes / threads as u64).max(1),
                ..request.limits
            };
            let search = Search::new(SearchConfig {
                tt: request.tt.clone(),
                stop: request.stop.clone(),
                limits: worker_limits,
                history: request.history.clone(),
                age: request.age,
                worker,
                emit_info: worker == 0,
                root_moves: request.root_moves.clone(),
            });
            let board = request.board.clone();
            handles.push(scope.spawn(move || search.run(&board, worker_limits)));
        }
        for handle in handles {
            results.push(handle.join().unwrap());
        }
    });
    let mut best = results[0];
    for candidate in results.into_iter().skip(1) {
        if candidate.depth > best.depth {
            best = candidate;
        }
    }
    best
}

pub fn perft(board: &Board, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let mut nodes = 0;
    board.generate_moves(|moves| {
        for mv in moves {
            if depth == 1 {
                nodes += 1;
            } else {
                let mut child = board.clone();
                child.play_unchecked(mv);
                nodes += perft(&child, depth - 1);
            }
        }
        false
    });
    nodes
}

pub fn generous_deadline() -> Instant {
    Instant::now() + Duration::from_secs(24 * 60 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_position_perft() {
        assert_eq!(perft(&Board::default(), 4), 197_281);
    }

    #[test]
    fn kiwipete_perft() {
        let board: Board = "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1"
            .parse()
            .unwrap();
        assert_eq!(perft(&board, 3), 97_862);
    }

    #[test]
    fn mate_score_round_trip() {
        for ply in [0, 1, 12, 63] {
            assert_eq!(
                score_from_table(score_to_table(MATE - 7, ply), ply),
                MATE - 7
            );
            assert_eq!(
                score_from_table(score_to_table(-MATE + 7, ply), ply),
                -MATE + 7
            );
        }
    }

    #[test]
    fn checkmate_beats_fifty_move_draw() {
        let board: Board = "8/8/2p5/3b1K1k/4p3/4Pp1R/5P2/8 b - - 100 113"
            .parse()
            .unwrap();
        let limits = Limits {
            deadline: generous_deadline(),
            max_depth: 1,
            max_nodes: u64::MAX,
            infinite: false,
        };
        let search = Search::new(SearchConfig {
            tt: Arc::new(Table::new(1)),
            stop: Arc::new(AtomicBool::new(false)),
            limits,
            history: vec![repetition_hash(&board)],
            age: 0,
            worker: 0,
            emit_info: false,
            root_moves: None,
        });
        assert_eq!(search.terminal(&board, 0), Some(-MATE));
    }

    #[test]
    fn quiescence_scores_stalemate_as_draw() {
        let board: Board = "7k/5K2/6Q1/8/8/8/8/8 b - - 0 1".parse().unwrap();
        let limits = Limits {
            deadline: generous_deadline(),
            max_depth: 1,
            max_nodes: u64::MAX,
            infinite: false,
        };
        let mut search = Search::new(SearchConfig {
            tt: Arc::new(Table::new(1)),
            stop: Arc::new(AtomicBool::new(false)),
            limits,
            history: vec![repetition_hash(&board)],
            age: 0,
            worker: 0,
            emit_info: false,
            root_moves: None,
        });
        assert_eq!(search.quiescence(&board, -INF, -10_000, 0, 0), Ok(0));
    }

    #[test]
    fn max_ply_still_recognizes_checkmate() {
        let board: Board = "7k/6Q1/6K1/8/8/8/8/8 b - - 0 1".parse().unwrap();
        let limits = Limits {
            deadline: generous_deadline(),
            max_depth: 1,
            max_nodes: u64::MAX,
            infinite: false,
        };
        let mut search = Search::new(SearchConfig {
            tt: Arc::new(Table::new(1)),
            stop: Arc::new(AtomicBool::new(false)),
            limits,
            history: vec![repetition_hash(&board)],
            age: 0,
            worker: 0,
            emit_info: false,
            root_moves: None,
        });
        assert_eq!(
            search.negamax(&board, 1, -INF, INF, MAX_PLY - 1, true),
            Ok(-MATE + MAX_PLY as i32 - 1)
        );
    }

    #[test]
    fn tt_keeps_rule_fifty_positions_separate() {
        let normal: Board = "4k3/8/8/8/8/8/8/R3K3 w - - 0 1".parse().unwrap();
        let near_draw: Board = "4k3/8/8/8/8/8/8/R3K3 w - - 99 1".parse().unwrap();
        let tt = Arc::new(Table::new(1));
        let run = |board: &Board| {
            let limits = Limits {
                deadline: generous_deadline(),
                max_depth: 1,
                max_nodes: u64::MAX,
                infinite: false,
            };
            Search::new(SearchConfig {
                tt: tt.clone(),
                stop: Arc::new(AtomicBool::new(false)),
                limits,
                history: vec![repetition_hash(board)],
                age: 0,
                worker: 0,
                emit_info: false,
                root_moves: None,
            })
            .run(board, limits)
            .score
        };
        assert!(run(&normal) > 400);
        assert_eq!(run(&near_draw), 0);
    }
}
