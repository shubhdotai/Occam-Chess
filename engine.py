"""Python bridge to the Occam Chess Rust UCI engine."""

import os
import subprocess
from pathlib import Path

import chess.engine


ROOT = Path(__file__).resolve().parent
BINARY = ROOT / "target" / "release" / "occam-chess"


def executable():
    sources = [ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / ".cargo" / "config.toml",
               *ROOT.joinpath("src").rglob("*.rs")]
    if not BINARY.exists() or any(
            source.exists() and source.stat().st_mtime_ns > BINARY.stat().st_mtime_ns
            for source in sources):
        subprocess.run(["cargo", "build", "--release"], cwd=ROOT, check=True)
    return str(BINARY)


class Engine:
    def __init__(self, threads=1):
        self.process = chess.engine.SimpleEngine.popen_uci([executable()])
        try:
            self.process.configure({"Threads": threads})
        except BaseException:
            self.process.quit()
            raise

    def choose(self, board, seconds=1.0, max_depth=64, info=None):
        depth = max_depth if max_depth and max_depth < 64 else None
        limit = chess.engine.Limit(time=max(0.001, seconds), depth=depth)
        result = self.process.play(
            board, limit, info=chess.engine.INFO_ALL if info else chess.engine.INFO_NONE)
        if info:
            score = result.info.get("score")
            value = score.pov(board.turn).score(mate_score=100_000) if score else 0
            info(result.info.get("depth", 0), value, result.info.get("nodes", 0),
                 result.info.get("time", 0.0), result.move)
        return result.move

    def close(self):
        if self.process is not None:
            self.process.quit()
            self.process = None


if __name__ == "__main__":
    binary = executable()
    os.execv(binary, [binary])
