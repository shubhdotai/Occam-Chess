"""Run rated-strength matches between Occam Chess and Stockfish."""

import argparse
import math
import shutil
from concurrent.futures import ProcessPoolExecutor, as_completed

import chess
import chess.engine
import chess.pgn

from engine import Engine, executable

OPENINGS = (
    "e2e4 e7e5 g1f3 b8c6",
    "e2e4 c7c5 g1f3 d7d6",
    "d2d4 d7d5 c2c4 e7e6",
    "d2d4 g8f6 c2c4 e7e6",
    "c2c4 e7e5 b1c3 g8f6",
    "g1f3 d7d5 d2d4 g8f6",
)


def play_game(number, seconds, elo, stockfish_path, threads=1):
    ours, stockfish = Engine(threads), None
    board = chess.Board()
    our_color = chess.WHITE if number % 2 else chess.BLACK
    game, node = chess.pgn.Game(), None
    game.headers.update(Event="Occam vs Stockfish", Round=str(number),
                        White="Occam" if our_color else "Stockfish",
                        Black="Stockfish" if our_color else "Occam")
    opening = OPENINGS[((number - 1) // 2) % len(OPENINGS)]
    for uci in opening.split():
        move = chess.Move.from_uci(uci)
        board.push(move)
        node = game.add_variation(move) if node is None else node.add_variation(move)
    try:
        stockfish = chess.engine.SimpleEngine.popen_uci(stockfish_path)
        stockfish.configure({"Threads": threads, "UCI_LimitStrength": True, "UCI_Elo": elo})
        while not board.is_game_over(claim_draw=True) and board.ply() < 300:
            move = (ours.choose(board, seconds) if board.turn == our_color else
                    stockfish.play(board, chess.engine.Limit(time=seconds)).move)
            board.push(move)
            node = game.add_variation(move) if node is None else node.add_variation(move)
    finally:
        try:
            ours.close()
        finally:
            if stockfish:
                stockfish.quit()
    result = board.result(claim_draw=True) if board.is_game_over(claim_draw=True) else "1/2-1/2"
    game.headers["Result"] = result
    points = 0.5 if result == "1/2-1/2" else int(result == ("1-0" if our_color else "0-1"))
    return number, game.headers["White"], game.headers["Black"], result, points, str(game)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--games", type=int, default=2)
    parser.add_argument("--time", type=float, default=0.25, help="seconds per move")
    parser.add_argument("--elo", type=int, default=2000, help="Stockfish target Elo")
    parser.add_argument("--stockfish", default=shutil.which("stockfish"))
    parser.add_argument("--threads", type=int, default=1, help="threads for each engine")
    parser.add_argument("--output", default="games.pgn")
    parser.add_argument("--parallel", action="store_true", help="run every game simultaneously")
    args = parser.parse_args()
    if not args.stockfish:
        parser.error("Stockfish was not found; pass --stockfish /path/to/stockfish")
    if args.games < 1:
        parser.error("--games must be at least 1")
    if not math.isfinite(args.time) or args.time <= 0:
        parser.error("--time must be a positive finite number")
    if not 1320 <= args.elo <= 3190:
        parser.error("--elo must be between Stockfish's limits: 1320 and 3190")
    if not 1 <= args.threads <= 16:
        parser.error("--threads must be between 1 and 16")
    executable()

    wins = draws = losses = points = 0

    def record(game, pgn):
        nonlocal wins, draws, losses, points
        number, white, black, result, game_points, text = game
        wins += game_points == 1
        draws += game_points == 0.5
        losses += game_points == 0
        points += game_points
        print(f"Game {number}: {white} - {black} {result}")
        print(text, file=pgn, end="\n\n")

    with open(args.output, "w") as pgn:
        if args.parallel:
            print(f"Starting {args.games} games in parallel…")
            with ProcessPoolExecutor(max_workers=args.games) as pool:
                games = [pool.submit(play_game, n, args.time, args.elo,
                                     args.stockfish, args.threads)
                         for n in range(1, args.games + 1)]
                for game in as_completed(games):
                    record(game.result(), pgn)
        else:
            for number in range(1, args.games + 1):
                record(play_game(number, args.time, args.elo,
                                 args.stockfish, args.threads), pgn)
    score = points / args.games
    print(f"\nResults: {wins} wins, {draws} draws, {losses} losses")
    print(f"Occam score: {points:g}/{args.games} ({score:.1%})")
    if 0 < score < 1:
        rating = args.elo + 400 * math.log10(score / (1 - score))
        print(f"Estimated Elo: {rating:.0f} (against Stockfish {args.elo})")
    else:
        print("Estimated Elo: not measurable without both won and lost points")
    print(f"Games saved to {args.output}")


if __name__ == "__main__":
    main()
