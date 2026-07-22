"""Visual chess: choose human, our AI, or Stockfish for either side."""

import argparse
import math
import shutil
import threading
import tkinter as tk

import chess
import chess.engine

from engine import Engine

PIECES = {chess.PAWN: "♟", chess.KNIGHT: "♞", chess.BISHOP: "♝",
          chess.ROOK: "♜", chess.QUEEN: "♛", chess.KING: "♚"}


class App:
    def __init__(self, root, white, black, seconds, stockfish, threads):
        self.root, self.players, self.seconds = root, [black, white], seconds
        self.board, self.selected, self.thinking = chess.Board(), None, False
        self.ai = self.stockfish = None
        try:
            if "stockfish" in self.players:
                self.stockfish = chess.engine.SimpleEngine.popen_uci(stockfish)
                self.stockfish.configure({"Threads": threads})
            if "ai" in self.players:
                self.ai = Engine(threads)
        except BaseException:
            if self.stockfish:
                self.stockfish.quit()
            if self.ai:
                self.ai.close()
            raise
        self.flipped = black == "human" and white != "human"
        self.canvas = tk.Canvas(root, width=640, height=640, highlightthickness=0)
        self.canvas.pack()
        self.status = tk.Label(root, font=("Helvetica", 15), pady=8)
        self.status.pack()
        self.canvas.bind("<Button-1>", self.click)
        root.protocol("WM_DELETE_WINDOW", self.close)
        self.draw()
        self.root.after(100, self.take_turn)

    def display_square(self, col, row):
        file, rank = (7 - col, row) if self.flipped else (col, 7 - row)
        return chess.square(file, rank)

    def draw(self):
        self.canvas.delete("all")
        for row in range(8):
            for col in range(8):
                square = self.display_square(col, row)
                color = "#f0d9b5" if (col + row) % 2 == 0 else "#b58863"
                if square == self.selected:
                    color = "#d6c34f"
                self.canvas.create_rectangle(col * 80, row * 80, (col + 1) * 80,
                                             (row + 1) * 80, fill=color, outline=color)
                piece = self.board.piece_at(square)
                if piece:
                    x, y = col * 80 + 40, row * 80 + 43
                    fill, edge = ("#fff", "#111") if piece.color else ("#111", "#fff")
                    for dx, dy in ((-1, 0), (1, 0), (0, -1), (0, 1)):
                        self.canvas.create_text(x + dx, y + dy, text=PIECES[piece.piece_type],
                                                fill=edge, font=("Arial", 54))
                    self.canvas.create_text(col * 80 + 40, row * 80 + 43,
                                            text=PIECES[piece.piece_type], fill=fill,
                                            font=("Arial", 54))
                if self.selected is not None and any(
                        m.from_square == self.selected and m.to_square == square
                        for m in self.board.legal_moves):
                    self.canvas.create_oval(col * 80 + 34, row * 80 + 34,
                                            col * 80 + 46, row * 80 + 46, fill="#555", outline="")
        outcome = self.board.outcome(claim_draw=True)
        if outcome:
            self.status.config(text=f"Game over: {outcome.result()} ({outcome.termination.name.lower()})")
        elif self.thinking:
            self.status.config(text=f"{self.players[self.board.turn].title()} is thinking…")
        else:
            self.status.config(text=f"{'White' if self.board.turn else 'Black'} to move")

    def click(self, event):
        if self.thinking or self.board.is_game_over(claim_draw=True) or self.players[self.board.turn] != "human":
            return
        square = self.display_square(event.x // 80, event.y // 80)
        if self.selected is not None:
            move = chess.Move(self.selected, square)
            if self.board.piece_at(self.selected).piece_type == chess.PAWN and chess.square_rank(square) in (0, 7):
                move = chess.Move(self.selected, square, chess.QUEEN)
            if move in self.board.legal_moves:
                self.board.push(move)
                self.selected = None
                self.draw()
                self.root.after(50, self.take_turn)
                return
        piece = self.board.piece_at(square)
        self.selected = square if piece and piece.color == self.board.turn else None
        self.draw()

    def take_turn(self):
        if self.board.is_game_over(claim_draw=True) or self.players[self.board.turn] == "human":
            return
        self.thinking = True
        self.draw()
        board = self.board.copy()
        player = self.players[board.turn]
        def think():
            if player == "ai":
                move = self.ai.choose(board, self.seconds)
            else:
                move = self.stockfish.play(board, chess.engine.Limit(time=self.seconds)).move
            self.root.after(0, lambda: self.finish_turn(move))
        threading.Thread(target=think, daemon=True).start()

    def finish_turn(self, move):
        self.board.push(move)
        self.thinking = False
        self.draw()
        self.root.after(100, self.take_turn)

    def close(self):
        try:
            if self.ai:
                self.ai.close()
        finally:
            try:
                if self.stockfish:
                    self.stockfish.quit()
            finally:
                self.root.destroy()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--white", choices=("human", "ai", "stockfish"), default="human")
    parser.add_argument("--black", choices=("human", "ai", "stockfish"), default="ai")
    parser.add_argument("--time", type=float, default=1.0, help="thinking seconds per move")
    parser.add_argument("--stockfish", default=shutil.which("stockfish"))
    parser.add_argument("--threads", type=int, default=1, choices=range(1, 17))
    args = parser.parse_args()
    if not math.isfinite(args.time) or args.time <= 0:
        parser.error("--time must be a positive finite number")
    if "stockfish" in (args.white, args.black) and not args.stockfish:
        parser.error("Stockfish was not found; pass --stockfish /path/to/stockfish")
    root = tk.Tk()
    root.title("Occam Chess")
    App(root, args.white, args.black, args.time, args.stockfish, args.threads)
    root.mainloop()


if __name__ == "__main__":
    main()
