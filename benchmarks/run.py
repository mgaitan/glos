"""Run from the repo root after cargo build --release --bins --examples."""
import json
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

GLOS = Path("target/release/glos").resolve()
REPEAT = GLOS.with_name("examples") / "repeat"


def document(i, n):
    following = (i + 1) % n
    platform = "android" if i % 10 == 0 else "desktop"
    return f"""(label-{i})=
# Guide {i}

Read {{ref}}`label-{following}` or [continue]({following}.md#setup).

## Setup

Install the {platform} package.[^one]

| Key | Value |
| --- | --- |
| host | local |
| port | 8080 |

[^one]: See the installation instructions.
"""


def timed(*cmd):
    start = time.perf_counter()
    run = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                         text=True, check=True)
    return (time.perf_counter() - start) * 1000, run.stderr


def measure(root, n):
    root.mkdir()
    for i in range(n):
        (root / f"{i}.md").write_text(document(i, n))
    cache = root / ".glos_cache"
    samples = {}

    def search(phase, parsed):
        ms, err = timed(GLOS, "android", root, "--stats")
        assert f"Parsed {parsed}  Reused {n-parsed}" in err, err
        data = {key: float(val) for key, val in
                re.findall(r"^  (\w+) ([\d.]+)$", err, re.MULTILINE)}
        data.update(wall=round(ms, 3), parsed=parsed, reused=n-parsed)
        samples.setdefault(phase, []).append(data)

    file = root / "0.md"
    for _ in range(3):
        if cache.exists():
            shutil.rmtree(cache)
        file.write_text(document(0, n))
        search("cold", n)
        search("warm", 0)
        file.write_text(document(0, n).replace("Install", "Download"))
        search("edit", 1)
        file.write_text(file.read_text().replace("(label-0)", "(new-label)"))
        search("rename", 1)
    results = {phase: {k: statistics.median(row[k] for row in rows)
                       for k in rows[0]} for phase, rows in samples.items()}
    results["cache_bytes"] = sum(p.stat().st_size for p in cache.iterdir())
    results["repeated_ms"] = float(subprocess.check_output([REPEAT, root]))
    if shutil.which("rg"):
        for name, cmd in [("rg", ["rg", "-l", "-tmd"]), ("glos", [GLOS, "-l"])]:
            results[name + "_files_ms"] = round(statistics.median(
                timed(*cmd, "android", root)[0] for _ in range(5)), 3)
    return results


if __name__ == "__main__":
    sizes = list(map(int, sys.argv[1:])) or [10, 100, 1000, 10000]
    with tempfile.TemporaryDirectory() as tmp:
        for size in sizes:
            print(json.dumps(dict(documents=size, **measure(Path(tmp) / str(size), size))),
                  flush=True)
