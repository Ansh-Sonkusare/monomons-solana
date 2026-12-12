"""Roster redo queue: regenerate app sprites in the house style (identity = current art, style = brannoc.png).

usage:
  uv run redo.py gen  [name...] [--cap 12]   # generate candidates for queued sprites (default: all not yet generated)
  uv run redo.py ship <name> <NN>            # move the app's current file to old/, install out/redo/<name>-NN.png
  uv run redo.py status                      # which sprites have candidates / are shipped
  uv run redo.py reprocess [name...]         # re-run processing on every raw candidate (after a pipeline change)

Resumable: a sprite that already has candidates in out/redo/ is skipped by `gen` unless named explicitly.
If any Codex run reports a usage limit, no new sprite starts; runs already in flight finish.
"""
import argparse, re, shutil, subprocess, sys, threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
PUB = HERE.parents[2] / "app" / "public"
OUT = HERE / "out" / "redo"
STYLE = PUB / "heroes" / "brannoc.png"
SHIPPED = HERE / "scenes" / "redo" / "SHIPPED"  # one "<name> <NN>" per line

# name -> (preset, app file, candidates). Order is the queue order.
QUEUE = {
    "seravine": ("hero", "heroes/seravine.png", 4), "korrath": ("hero", "heroes/korrath.png", 4),
    "ilyth": ("hero", "heroes/ilyth.png", 4), "maelis": ("hero", "heroes/maelis.png", 4),
    "quill": ("hero", "heroes/quill.png", 3), "tamsin": ("hero", "heroes/tamsin.png", 3),
    "oskar": ("hero", "heroes/oskar.png", 3), "ysolde": ("hero", "heroes/ysolde.png", 3),
    "kael": ("hero", "heroes/kael.png", 3),
    "enemy-slime": ("monster", "monsters/enemy-slime.png", 3),
    "enemy-foxspirit": ("monster", "monsters/enemy-foxspirit.png", 3),
    "enemy-golem": ("monster", "monsters/enemy-golem.png", 3),
    "enemy-wyrm": ("monster", "monsters/enemy-wyrm.png", 3),
    "mossling": ("monster", "monsters/mossling.png", 3), "voltwing": ("monster", "monsters/voltwing.png", 3),
    "aurelion": ("monster", "monsters/aurelion.png", 3),
    "emberpup": ("creature", "creatures/emberpup.png", 3), "mossback": ("creature", "creatures/mossback.png", 3),
    "glimmermoth": ("creature", "creatures/glimmermoth.png", 3),
    "bristlefang": ("creature", "creatures/bristlefang.png", 3),
    "puddlewisp": ("creature", "creatures/puddlewisp.png", 3), "galeling": ("creature", "creatures/galeling.png", 3),
}
LIMIT = re.compile(r"usage limit|rate limit|quota|too many requests|429", re.I)
stop = threading.Event()


def candidates(name):
    return sorted(OUT.glob(f"{name}-[0-9][0-9].png"))


def run(name, n):
    if stop.is_set():
        print(f"{name}: skipped (usage limit hit)", flush=True)
        return
    preset, rel, _ = QUEUE[name]
    old = PUB / Path(rel).parent / "old" / Path(rel).name
    ident = old if name in shipped() and old.exists() else PUB / rel  # always the pre-redo art
    subprocess.run(["uv", "run", "pixel.py", "run", preset, f"scenes/redo/{name}.txt", str(OUT / f"{name}.png"),
                    "--ref", str(ident), "--style-ref", str(STYLE), "-n", str(n)], cwd=HERE)
    logs = list((OUT / "raw").glob(f"{name}-*.log"))
    if any(LIMIT.search(l.read_text(errors="ignore")) for l in logs if not l.with_suffix(".png").exists()):
        stop.set()
        print(f"{name}: USAGE LIMIT, no new sprites will start", flush=True)
    print(f"{name}: {len(candidates(name))} candidates", flush=True)


def shipped():
    return dict(l.split() for l in SHIPPED.read_text().splitlines() if l.strip()) if SHIPPED.exists() else {}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cmd", choices=["gen", "ship", "status", "reprocess"])
    ap.add_argument("args", nargs="*")
    ap.add_argument("--cap", type=int, default=12, help="max concurrent Codex generations")
    ap.add_argument("-n", type=int, help="candidates per sprite (default: the queue's)")
    a = ap.parse_args()
    if a.cmd == "status":
        s = shipped()
        for name in QUEUE:
            print(f"{name:16} candidates {len(candidates(name))}  {'shipped ' + s[name] if name in s else ''}")
    elif a.cmd == "reprocess":
        for name in a.args or QUEUE:
            for raw in sorted((OUT / "raw").glob(f"{name}-[0-9][0-9].png")):
                subprocess.run(["uv", "run", "pixel.py", "process", QUEUE[name][0], str(raw),
                                str(OUT / raw.name)], cwd=HERE, stdout=subprocess.DEVNULL)
    elif a.cmd == "ship":
        name, nn = a.args
        rel = QUEUE[name][1]
        src, dst = OUT / f"{name}-{nn}.png", PUB / rel
        if Image.open(src).size != Image.open(dst).size:
            sys.exit(f"size mismatch {Image.open(src).size} vs {Image.open(dst).size}")
        old = dst.parent / "old" / dst.name
        old.parent.mkdir(exist_ok=True)
        if not old.exists():
            shutil.move(dst, old)
        shutil.copy(src, dst)
        SHIPPED.write_text("".join(f"{k} {v}\n" for k, v in {**shipped(), name: nn}.items()))
        print(f"{dst.relative_to(PUB)} <- {src.name} (old in {old.relative_to(PUB)})")
    else:
        names = a.args or [k for k in QUEUE if not candidates(k)]
        slots, take = threading.Semaphore(a.cap), threading.Lock()
        def job(name):
            n = a.n or QUEUE[name][2]
            with take:  # take all n permits at once, in queue order, so two sprites never hold half each
                for _ in range(n):
                    slots.acquire()
            try:
                run(name, n)
            finally:
                for _ in range(n):
                    slots.release()
        with ThreadPoolExecutor(len(names)) as ex:
            list(ex.map(job, names))


if __name__ == "__main__":
    main()
