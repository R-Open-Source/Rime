"""Collect fixed-size samples of Rime, only on a disposable Intel CI simulator."""
import os
import re
import subprocess
import sys
import time
from pathlib import Path


def reader(sim):
    # ps comm prints executable names, not arguments or environment values.
    out = subprocess.check_output(["ps", "-axww", "-o", "pid=,state=,pcpu=,rss=,comm="], text=True)
    for line in out.splitlines():
        fields = line.split(None, 4)
        if len(fields) == 5 and f"/Devices/{sim}/" in fields[4] and fields[4].endswith("/Rime.app/Rime"):
            return fields[:4]
    return None


def profile(sim, base):
    details = Path(base + "-stall.txt")
    raw = Path(base + "-sample.txt")
    log = Path(base + "-tests.log")
    last_size = 0
    changed = 0
    recorded = 0
    # Only the test application's main-thread symbols are retained, not the
    # environment, process list, memory contents or raw profiling reports.
    with details.open("w") as out:
        while os.getppid() != 1 and recorded < 10:
            time.sleep(4)
            if not log.is_file():
                continue
            size = log.stat().st_size
            now = time.monotonic()
            if size != last_size:
                last_size, changed = size, now
            proc = reader(sim)
            if proc is None or now - changed < 18:
                continue
            pid, state, cpu, memory = proc
            print(time.strftime("%H:%M:%S", time.gmtime()), "Rime", state, "CPU", cpu, "RSS KiB", memory,
                  "test log unchanged for", int(now - changed), "s", file=out, flush=True)
            try:
                subprocess.run(["sample", pid, "1", "20", "-file", raw], timeout=10, check=True,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                graph = raw.read_text(errors="replace").split("Call graph:", 1)[-1]
                main = re.split(r"(?m)^\s*\d+ Thread_", graph, maxsplit=2)
                if len(main) > 1:
                    symbols = [s.strip().split("  (in ")[0][:160] for s in main[1].splitlines()
                               if "  (in " in s and "/" not in s]
                    print("\n".join(symbols[-35:]), file=out, flush=True)
            except (OSError, subprocess.SubprocessError):
                print("Sample unavailable", file=out, flush=True)
            finally:
                raw.unlink(missing_ok=True)
            recorded += 1
            time.sleep(12)


if __name__ == "__main__":
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or os.uname().machine != "x86_64":
        sys.exit("Only for hosted Intel simulators")
    profile(sys.argv[1], sys.argv[2])
