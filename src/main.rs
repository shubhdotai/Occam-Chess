mod eval;
mod search;
mod uci_move;

use std::io::{self, BufRead, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cozy_chess::{Board, Color, Move};
use search::{Limits, SearchRequest, Table, generous_deadline, perft, search_parallel};

const BOOK: &[&str] = &[
    "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6 e1g1 f8e7",
    "e2e4 c7c5 g1f3 d7d6 d2d4 c5d4 f3d4 g8f6 b1c3 a7a6",
    "e2e4 e7e6 d2d4 d7d5 b1c3 g8f6 e4e5 f6d7",
    "d2d4 d7d5 c2c4 e7e6 b1c3 g8f6 c1g5 f8e7",
    "d2d4 g8f6 c2c4 e7e6 b1c3 f8b4 e2e3 e8g8",
    "c2c4 e7e5 b1c3 g8f6 g2g3 d7d5 c4d5 f6d5",
    "g1f3 d7d5 d2d4 g8f6 c2c4 e7e6 b1c3",
];

fn send(message: impl std::fmt::Display) {
    println!("{message}");
    io::stdout().flush().unwrap();
}

fn position(words: &[&str]) -> Option<(Board, Vec<u64>, Vec<String>, bool)> {
    let move_at = words
        .iter()
        .position(|word| *word == "moves")
        .unwrap_or(words.len());
    let from_start = words.first() == Some(&"startpos");
    let mut board = if from_start {
        Board::default()
    } else if words.first() == Some(&"fen") {
        words.get(1..move_at)?.join(" ").parse().ok()?
    } else {
        return None;
    };
    let mut hashes = vec![eval::repetition_hash(&board)];
    let mut played = Vec::new();
    if move_at < words.len() {
        for text in &words[move_at + 1..] {
            let mv = uci_move::parse(&board, text)?;
            board.play_unchecked(mv);
            hashes.push(eval::repetition_hash(&board));
            played.push((*text).to_owned());
        }
    }
    Some((board, hashes, played, from_start))
}

fn book_move(board: &Board, moves: &[String], age: u8) -> Option<Move> {
    let mut choices = Vec::new();
    for line in BOOK {
        let line = line.split_whitespace().collect::<Vec<_>>();
        if moves.len() < line.len()
            && moves
                .iter()
                .map(String::as_str)
                .eq(line[..moves.len()].iter().copied())
        {
            choices.push(line[moves.len()]);
        }
    }
    choices.sort_unstable();
    choices.dedup();
    if choices.is_empty() {
        return None;
    }
    let text = choices[(board.hash() as usize ^ age as usize) % choices.len()];
    uci_move::parse(board, text)
}

fn number_after(words: &[&str], name: &str) -> Option<u64> {
    words
        .iter()
        .position(|word| *word == name)
        .and_then(|index| words.get(index + 1))
        .and_then(|value| value.parse().ok())
}

fn limits(words: &[&str], board: &Board, overhead: u64) -> Limits {
    let infinite = words.contains(&"infinite") || words.contains(&"ponder");
    let mut max_depth = number_after(words, "depth")
        .unwrap_or(if infinite { 127 } else { 64 })
        .min(127);
    if let Some(moves) = number_after(words, "mate") {
        max_depth = max_depth.min(moves.saturating_mul(2).max(1));
    }
    let think = if infinite {
        None
    } else if let Some(ms) = number_after(words, "movetime") {
        Some(ms)
    } else {
        let side = if board.side_to_move() == Color::White {
            "w"
        } else {
            "b"
        };
        number_after(words, &format!("{side}time")).map(|remaining| {
            let increment = number_after(words, &format!("{side}inc")).unwrap_or(0);
            let moves = number_after(words, "movestogo").unwrap_or(24).max(1);
            (remaining / moves + increment * 3 / 4).clamp(10, (remaining / 2).max(10))
        })
    };
    let deadline = think.map_or_else(generous_deadline, |ms| {
        Instant::now() + Duration::from_millis(ms.saturating_sub(overhead).max(1))
    });
    Limits {
        deadline,
        max_depth: max_depth as i32,
        max_nodes: number_after(words, "nodes").unwrap_or(u64::MAX).max(1),
        infinite,
    }
}

fn search_moves(words: &[&str], board: &Board) -> Option<Vec<Move>> {
    const OPTIONS: &[&str] = &[
        "wtime",
        "btime",
        "winc",
        "binc",
        "movestogo",
        "depth",
        "nodes",
        "mate",
        "movetime",
        "infinite",
        "ponder",
    ];
    let start = words.iter().position(|word| *word == "searchmoves")? + 1;
    let mut moves = Vec::new();
    for text in &words[start..] {
        if OPTIONS.contains(text) {
            break;
        }
        if let Some(mv) = uci_move::parse(board, text) {
            moves.push(mv);
        }
    }
    Some(moves)
}

struct Job {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

fn finish(job: &mut Option<Job>, stop: bool) {
    if let Some(job) = job.take() {
        if stop {
            job.stop.store(true, Ordering::Relaxed);
        }
        let _ = job.handle.join();
    }
}

fn divide(board: &Board, depth: u32) {
    let start = Instant::now();
    if depth == 0 {
        send("nodes 1 time 0");
        send("bestmove 0000");
        return;
    }
    let mut total = 0;
    board.generate_moves(|moves| {
        for mv in moves {
            let mut child = board.clone();
            child.play_unchecked(mv);
            let nodes = if depth <= 1 {
                1
            } else {
                perft(&child, depth - 1)
            };
            total += nodes;
            send(format!("{}: {nodes}", uci_move::format(board, mv)));
        }
        false
    });
    send(format!(
        "nodes {total} time {}",
        start.elapsed().as_millis()
    ));
    send("bestmove 0000");
}

fn main() {
    let stdin = io::stdin();
    let mut board = Board::default();
    let mut hashes = vec![eval::repetition_hash(&board)];
    let mut moves = Vec::new();
    let mut book_position = true;
    let mut hash_mb = 64usize;
    let mut tt = Arc::new(Table::new(hash_mb));
    let mut threads = 1usize;
    let mut overhead = 10u64;
    let mut own_book = true;
    let mut age = 0u8;
    let mut job: Option<Job> = None;

    for line in stdin.lock().lines().map_while(Result::ok) {
        let words = line.split_whitespace().collect::<Vec<_>>();
        let Some(command) = words.first().copied() else {
            continue;
        };
        match command {
            "uci" => {
                send("id name Occam Chess 0.1");
                send("id author Codex and Shubhdotai");
                send("option name Hash type spin default 64 min 1 max 4096");
                send("option name Threads type spin default 1 min 1 max 16");
                send("option name Move Overhead type spin default 10 min 0 max 1000");
                send("option name OwnBook type check default true");
                send("option name Clear Hash type button");
                send("uciok");
            }
            "isready" => send("readyok"),
            "setoption" => {
                finish(&mut job, true);
                let name_at = words.iter().position(|word| *word == "name").unwrap_or(0) + 1;
                let value_at = words
                    .iter()
                    .position(|word| *word == "value")
                    .unwrap_or(words.len());
                let name = words.get(name_at..value_at).unwrap_or(&[]).join(" ");
                let value = words.get(value_at + 1).copied().unwrap_or("");
                match name.as_str() {
                    "Hash" => {
                        if let Ok(size) = value.parse::<usize>() {
                            hash_mb = size.clamp(1, 4096);
                            tt = Arc::new(Table::new(hash_mb));
                        }
                    }
                    "Threads" => {
                        if let Ok(count) = value.parse::<usize>() {
                            threads = count.clamp(1, 16);
                        }
                    }
                    "Move Overhead" => {
                        if let Ok(ms) = value.parse::<u64>() {
                            overhead = ms.min(1000);
                        }
                    }
                    "OwnBook" => own_book = value.eq_ignore_ascii_case("true"),
                    "Clear Hash" => tt.clear(),
                    _ => {}
                }
            }
            "ucinewgame" => {
                finish(&mut job, true);
                tt.clear();
                age = age.wrapping_add(1);
            }
            "position" => {
                finish(&mut job, true);
                if let Some(state) = position(&words[1..]) {
                    (board, hashes, moves, book_position) = state;
                }
            }
            "go" => {
                finish(&mut job, true);
                if words.get(1) == Some(&"perft") {
                    divide(&board, number_after(&words, "perft").unwrap_or(1) as u32);
                    continue;
                }
                age = age.wrapping_add(1);
                let root_moves = search_moves(&words, &board);
                if own_book
                    && book_position
                    && root_moves.is_none()
                    && number_after(&words, "depth").is_none()
                    && !words.contains(&"infinite")
                    && !words.contains(&"ponder")
                    && let Some(mv) = book_move(&board, &moves, age)
                {
                    send(format!("bestmove {}", uci_move::format(&board, mv)));
                    continue;
                }
                let limits = limits(&words, &board, overhead);
                let stop = Arc::new(AtomicBool::new(false));
                let search_stop = stop.clone();
                let search_board = board.clone();
                let output_board = board.clone();
                let search_hashes = hashes.clone();
                let search_tt = tt.clone();
                let search_threads = threads;
                let handle = std::thread::spawn(move || {
                    let result = search_parallel(SearchRequest {
                        board: search_board,
                        history: search_hashes,
                        tt: search_tt,
                        stop: search_stop,
                        limits,
                        age,
                        threads: search_threads,
                        root_moves,
                    });
                    send(format!(
                        "bestmove {}",
                        result
                            .best
                            .map_or("0000".to_owned(), |mv| uci_move::format(&output_board, mv))
                    ));
                });
                job = Some(Job { stop, handle });
            }
            "stop" => finish(&mut job, true),
            "quit" => {
                finish(&mut job, true);
                break;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_replays_history() {
        let (board, hashes, moves, from_start) =
            position(&["startpos", "moves", "e2e4", "e7e5"]).unwrap();
        assert_eq!(moves, ["e2e4", "e7e5"]);
        assert_eq!(hashes.len(), 3);
        assert_eq!(board.side_to_move(), Color::White);
        assert!(from_start);
    }
}
