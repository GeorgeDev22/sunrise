"""Fork-only measurement: log the server's huge pages; place its threads as the arm says."""
import os, re, sys, time
from pathlib import Path

arm, log = sys.argv[1], open(sys.argv[2], 'a')
siblings = Path('/sys/devices/system/cpu/cpu0/topology/thread_siblings_list').read_text().strip()
core = {int(n) for part in re.split(',', siblings) for n in
        (range(int(part.split('-')[0]), int(part.split('-')[-1]) + 1))}
others = set(range(os.cpu_count())) - core
last = {}
while True:
    time.sleep(5)
    best = None
    for p in Path('/proc').glob('[0-9]*'):
        try:
            exe = os.readlink(p / 'exe')
            if 'bots' in exe or not re.search(r'/(main|stack)/', exe):
                continue
            rows = []
            for t in (p / 'task').iterdir():
                f = (t / 'stat').read_text().rsplit(')', 1)[1].split()
                rows.append((int(t.name), (t / 'comm').read_text().strip(), int(f[11]) + int(f[12]), int(f[16])))
            total = sum(r[2] for r in rows)
            if best is None or total > best[0]:
                best = (total, p, rows)
        except OSError:
            continue
    if best is None or best[0] < 500:
        continue
    _, p, rows = best
    low = min(r[3] for r in rows)
    used = {r[0]: r[2] - last.get(r[0], 0) for r in rows}
    last = {r[0]: r[2] for r in rows}
    named = [r for r in rows if r[1].startswith('sunrise-client')]
    tick = max(named or rows, key=lambda r: used[r[0]])
    # pin: the tick on one CPU, the rest off its core. soft: the tick anywhere on that core.
    # share: the tick on one CPU, the rest everywhere else, its sibling too.
    if arm != 'base':
        one = {min(core)}
        mine = core if arm == 'soft' else one
        rest = set(range(os.cpu_count())) - one if arm == 'share' else others
        for r in rows:
            try:
                os.sched_setaffinity(r[0], mine if r[0] == tick[0] else rest)
            except OSError:
                pass
    try:
        m = (p / 'smaps_rollup').read_text()
        huge, rss = (re.search(k + r':\s+(\d+)', m).group(1) for k in ('AnonHugePages', 'Rss'))
    except (OSError, AttributeError):
        continue
    print(int(time.time()), arm, 'huge_kb', huge, 'rss_kb', rss, 'tick', tick[1], used[tick[0]],
          'others', sum(used.values()) - used[tick[0]], 'core', sorted(core), file=log, flush=True)
