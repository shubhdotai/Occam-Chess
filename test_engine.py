import os
import re
import select
import subprocess
import time
import unittest
from pathlib import Path

import chess
import chess.engine

from engine import Engine


ROOT = Path(__file__).parent
BINARY = ROOT / "target" / "release" / "occam-chess"


class EngineTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        subprocess.run(
            ["cargo", "build", "--release", "--quiet"],
            cwd=ROOT,
            check=True,
            timeout=120,
        )

    def engine(self):
        engine = Engine()
        close = getattr(engine, "close", None)
        if close:
            self.addCleanup(close)
        return engine

    def test_release_binary_and_uci_are_available(self):
        self.assertTrue(BINARY.is_file())
        self.assertTrue(os.access(BINARY, os.X_OK))
        result = subprocess.run(
            [BINARY],
            input="uci\nisready\nquit\n",
            text=True,
            capture_output=True,
            check=True,
            timeout=1,
        )
        self.assertIn("id name Occam Chess", result.stdout)
        self.assertIn("uciok", result.stdout)
        self.assertIn("readyok", result.stdout)

    def test_standard_uci_castling_round_trip(self):
        result = subprocess.run(
            [BINARY],
            input=("setoption name OwnBook value false\n"
                   "position fen r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1\n"
                   "go searchmoves e1g1 depth 2\nquit\n"),
            text=True,
            capture_output=True,
            check=True,
            timeout=1,
        )
        self.assertIn("bestmove e1g1", result.stdout)

    def test_wrapper_returns_legal_move_without_changing_board(self):
        board = chess.Board("r2qkb1r/p3pppp/2p2n2/np1P1b2/Q2P4/4PN2/PP3PPP/RNB1KB1R w KQkq - 0 8")
        before = board.copy()
        move = self.engine().choose(board, 0.05, 2)
        self.assertIn(move, board.legal_moves)
        self.assertEqual(board.fen(), before.fen())
        self.assertEqual(board.move_stack, before.move_stack)

    def test_finds_mate_in_one(self):
        board = chess.Board("7k/5Q2/7K/8/8/8/8/8 w - - 0 1")
        move = self.engine().choose(board, 0.05, 2)
        board.push(move)
        self.assertTrue(board.is_checkmate(), move)

    def test_takes_a_free_queen(self):
        board = chess.Board("4k3/8/8/8/3q4/8/3R4/4K3 w - - 0 1")
        move = self.engine().choose(board, 0.05, 3)
        self.assertEqual(move, chess.Move.from_uci("d2d4"))

    def test_published_perft_positions(self):
        commands = """\
position startpos
go perft 5
position fen r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1
go perft 4
position fen 8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1
go perft 6
position fen r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1
go perft 5
quit
"""
        result = subprocess.run(
            [BINARY],
            input=commands,
            text=True,
            capture_output=True,
            check=True,
            timeout=3,
        )
        totals = [int(value) for value in re.findall(r"^nodes (\d+) time", result.stdout, re.M)]
        self.assertEqual(totals, [4_865_609, 4_085_603, 11_030_083, 15_833_292])

    def test_third_repetition_from_position_history_is_a_draw(self):
        board = chess.Board()
        for uci in ("g1f3", "g8f6", "f3g1", "f6g8") * 2:
            board.push_uci(uci)
        self.assertTrue(board.can_claim_threefold_repetition())

        engine = self.engine()
        analysis = engine.process.analyse(board, chess.engine.Limit(depth=3))
        self.assertEqual(analysis["score"].pov(board.turn).score(), 0)

    def test_uci_stop_is_responsive(self):
        process = subprocess.Popen(
            [BINARY],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
        )

        def cleanup():
            if process.poll() is None:
                process.kill()
                process.wait()
            for stream in (process.stdin, process.stdout, process.stderr):
                stream.close()

        self.addCleanup(cleanup)

        def send(command):
            process.stdin.write((command + "\n").encode())
            process.stdin.flush()

        def read_until(token, timeout):
            output = b""
            deadline = time.monotonic() + timeout
            while token not in output:
                remaining = deadline - time.monotonic()
                self.assertGreater(remaining, 0, output.decode(errors="replace"))
                ready, _, _ = select.select([process.stdout], [], [], remaining)
                self.assertTrue(ready, output.decode(errors="replace"))
                chunk = os.read(process.stdout.fileno(), 4096)
                self.assertTrue(chunk, output.decode(errors="replace"))
                output += chunk
            return output.decode()

        def read_available():
            output = b""
            while select.select([process.stdout], [], [], 0)[0]:
                output += os.read(process.stdout.fileno(), 4096)
            return output

        send("uci")
        read_until(b"uciok", 1)
        send("position startpos")
        send("go infinite")
        time.sleep(0.05)
        self.assertNotIn(b"bestmove", read_available())
        started = time.monotonic()
        send("stop")
        output = read_until(b"bestmove", 1)
        self.assertLess(time.monotonic() - started, 0.5)
        self.assertRegex(output, r"bestmove [a-h][1-8][a-h][1-8][qrbn]?")

        send("position fen 7k/5Q2/7K/8/8/8/8/8 w - - 0 1")
        send("go infinite")
        time.sleep(0.05)
        self.assertNotIn(b"bestmove", read_available())
        send("stop")
        read_until(b"bestmove", 1)

        send("position fen 7k/6Q1/6K1/8/8/8/8/8 b - - 0 1")
        send("go infinite")
        time.sleep(0.05)
        self.assertNotIn(b"bestmove", read_available())
        send("stop")
        read_until(b"bestmove", 1)
        send("quit")
        process.wait(timeout=1)

    def test_plays_a_legal_short_game(self):
        board, engine = chess.Board(), self.engine()
        for _ in range(12):
            move = engine.choose(board, 0.02, 2)
            self.assertIn(move, board.legal_moves)
            board.push(move)


if __name__ == "__main__":
    unittest.main()
