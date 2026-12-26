"""Non-invasive Linux process-tree sampling for the native photo quiz benchmark.

Linux procfs only; process identities include starttime to tolerate PID reuse.
RSS sums shared mappings more than once; PSS apportions them. This is a sampled
measurement, not an allocator count or a process-group/cgroup peak.
"""
from pathlib import Path
import json
import os
import threading
import time

CLOCK_TICKS = os.sysconf("SC_CLK_TCK")
PAGE_SIZE = os.sysconf("SC_PAGE_SIZE")


def parse_stat(line):
    # comm is parenthesized and may itself contain spaces or parentheses.
    left, right = line.index("("), line.rindex(")")
    pid = int(line[:left])
    fields = line[right+2:].split()
    return dict(pid=pid, ppid=int(fields[1]), starttime=int(fields[19]),
                cpu_ticks=int(fields[11])+int(fields[12]),
                rss_bytes=max(0, int(fields[21]))*PAGE_SIZE)


def read_pss(path):
    try:
        for line in (path/"smaps_rollup").read_text().splitlines():
            if line.startswith("Pss:"):
                return int(line.split()[1])*1024
    except (OSError, ValueError):
        pass
    return None


def read_tree(root_pid, known, proc=Path("/proc")):
    stats = {}
    for path in proc.iterdir():
        if not path.name.isdigit():
            continue
        try:
            item = parse_stat((path/"stat").read_text())
        except (OSError, ValueError, IndexError):
            continue
        stats[item["pid"]] = item

    # Include previously observed surviving descendants even if reparented,
    # but never include a reused PID with a different process starttime.
    pids = {p for p, item in stats.items()
            if (p, item["starttime"]) in known}
    if root_pid in stats:
        root = stats[root_pid]
        if not known or (root_pid, root["starttime"]) in known:
            pids.add(root_pid)
    # A descendant can have a lower PID than its parent.
    changed = True
    while changed:
        before = len(pids)
        pids.update(p for p, item in stats.items() if item["ppid"] in pids)
        changed = len(pids) != before

    tracked = []
    for p in sorted(pids):
        item = stats[p]
        known.add((p,item["starttime"]))
        item["pss_bytes"] = read_pss(proc/str(p))
        tracked.append(item)
    return tracked


class Metrics:
    def __init__(self, output, mode):
        self.output = output
        self.mode = mode
        self.t0 = time.monotonic()
        self.events = {}
        self.samples = []
        self.probes = []
        self.error = None
        self.phase = "startup"
        self.stop_event = threading.Event()
        self.thread = None

    def now(self):
        return time.monotonic()-self.t0

    def mark(self, name, value=None):
        self.events[name] = self.now() if value is None else value

    def start(self, pid):
        self.thread = threading.Thread(target=self.sample, args=(pid,), daemon=True)
        self.thread.start()

    def sample(self, pid):
        known = set()
        try:
            while not self.stop_event.is_set():
                started = self.now()
                phase = self.phase
                processes = read_tree(pid, known)
                self.samples.append(dict(t=started, ended=self.now(), phase=phase, processes=processes))
                self.stop_event.wait(.2)
        except Exception as exc:
            self.error = repr(exc)

    def settle(self, phase, seconds=5):
        self.phase = phase
        self.mark(phase+"_start")
        time.sleep(seconds)
        self.mark(phase+"_end")
        self.phase = "transition"

    def probe(self, start, end, score, fully_checked):
        self.probes.append({"capture_started":start,"capture_ended":end,"match_score":score,
                            "full_verification":fully_checked})
        if fully_checked and score >= .8 and "photo_observed" not in self.events:
            self.mark("photo_observed", end)

    def finish(self, success):
        self.stop_event.set()
        if self.thread:
            self.thread.join(timeout=3)
        self.output.joinpath("measurements.json").write_text(json.dumps({
            "schema": 1, "mode": self.mode,
            "clock_ticks_per_second": CLOCK_TICKS,
            "phase_events_s": self.events,
            "photo_capture_probes": self.probes,
            "samples": self.samples, "sampling_error": self.error, "success": success,
        }, indent=2))
