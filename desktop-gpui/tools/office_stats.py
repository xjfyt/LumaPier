"""Summarize numeric office-observer traces using Python 3.10 or later.

    python tools/office_stats.py run1.csv run2.csv > comparison.csv

Rows start with relative microseconds on the viewer. The remaining columns
are event type followed by the fields listed here.

    0,media_message_bytes,path     path 0 relay / 1 LAN / 2 tailnet
    1                              successful decode
    2,width,height,scene,phase,value
    3                              observer overflow, discard trace

Type 2 is the first visible prepaint of a new image. Phase 2 uses -1/0/1
for a regressed/repeated/advanced page counter. Phase 3 gives the total
animation callbacks at rest. Scene 0 means no valid office marker. The
viewer cannot measure physical screen presentation with these events.
"""
import csv
import sys
from bisect import bisect_left
from itertools import groupby, pairwise
from pathlib import Path

SECOND = 1_000_000
SECONDS = {1: 20, 2: 60, 4: 15}
PATHS = ('Relay', 'Lan', 'Tailnet')


def valid(row):
    match row:
        case [_, 0, size, route]:
            return size > 0 and 0 <= route < len(PATHS)
        case [_, 1]:
            return True
        case [_, 2, w, h, scene, phase, value] if w > 0 and h > 0:
            if phase == 2 and scene in SECONDS:
                return -1 <= value <= 1
            if phase == 3 and scene in SECONDS:
                return 0 <= value <= 65535
            return value == 0 and (scene, phase) in ((0, 0), (1, 1), (3, 0))
        case [_, 3]:
            raise ValueError('observer overflow, discard trace')
        case _:
            return False


def read(path):
    rows = []
    with Path(path).open('rb') as stream:
        for number, line in enumerate(stream, 1):
            try:
                row = tuple(map(int, line.split(b',')))
            except ValueError:
                raise ValueError(f'invalid numeric row {number}') from None
            if not valid(row) or row[0] < 0:
                raise ValueError(f'invalid event at row {number}')
            rows.append(row)
    return sorted(rows, key=lambda row: row[0])


def worst_second(times, start, end):
    # Counts over [t,t+1s) can only decrease as a frame leaves the left side.
    starts = [start] + [t + 1 for t in times if t < end - SECOND]
    return min((bisect_left(times, t + SECOND) - bisect_left(times, t), (t - start) / 1000)
               for t in starts)


def summarize(rows):
    paints = [r for r in rows if r[1] == 2]
    marked = (r for r in paints if r[4])
    groups = [(key, list(g)) for key, g in groupby(marked, lambda r: r[4:6])]
    for j, ((scene, phase), moving) in enumerate(groups):
        if phase != 2:
            continue
        if j + 1 == len(groups) or groups[j + 1][0] != (scene, 3):
            yield {'scene': scene, 'status': 'incomplete'}
            continue
        # A single viewer-clock window for arrival, decode and prepaint.
        # Keep leading/trailing offsets separate from the inter-frame gaps.
        done = groups[j + 1][1][0]
        seconds = SECONDS[scene]
        end = done[0]
        start = end - seconds * SECOND
        first, last = moving[0][0], moving[-1][0]
        window = [r for r in paints if start <= r[0] < end]
        events = [r for r in rows if start <= r[0] < end]
        packets = [r for r in events if r[1] == 0]
        routes = {r[3] for r in packets}
        width, height = done[2:4]
        invalid = sum(r[4] == 0 for r in window)
        repeats = sum(r[6] == 0 for r in moving)
        backwards = sum(r[6] < 0 for r in moving)
        times = [r[0] for r in moving if r[6] == 1 and start <= r[0] < end]
        gaps = sorted(y - x for x, y in pairwise(times))
        issues = []
        if len(routes) != 1:
            issues.append('route-change' if routes else 'no-media')
        if any(r[2:4] != done[2:4] for r in window):
            issues.append('resized')
        if invalid:
            issues.append('unreadable')
        if any(r[4:6] != (scene, 2) for r in window if r[4]):
            issues.append('mixed-phases')
        if abs(first - start) > 2 * SECOND or end - last > 2 * SECOND:
            issues.append('boundary-gap')
        if backwards:
            issues.append('backwards')
        if not gaps or done[6] == 0:
            issues.append('insufficient-motion')
        minimum, offset = worst_second(times, start, end)
        yield dict(
            scene=scene, seconds=seconds, status='+'.join(issues) or 'ok',
            path=PATHS[packets[0][3]] if len(routes) == 1 else 'unknown',
            width=width, height=height, source_raf_hz=round(done[6] / seconds, 3),
            recv_fps=round(len(packets) / seconds, 3),
            decoded_fps=round(sum(r[1] == 1 for r in events) / seconds, 3),
            prepaint_fps=round(len(window) / seconds, 3),
            advancing_fps=round(len(times) / seconds, 3),
            payload_mbps=round(sum(r[2] for r in packets) * 8e-6 / seconds, 3),
            p95_ms=gaps[(len(gaps) * 95 - 1) // 100] / 1000 if gaps else '',
            max_ms=gaps[-1] / 1000 if gaps else '',
            over100=sum(g > 100_000 for g in gaps),
            over200=sum(g > 200_000 for g in gaps),
            worst_second=minimum, worst_start_ms=offset,
            first_offset_ms=(first - start) / 1000, tail_ms=(end - last) / 1000,
            unreadable=invalid, nonadvancing=repeats, backwards=backwards,
        )


def main(paths):
    records = []
    for i, path in enumerate(paths, 1):
        try:
            rows = read(path)
        except OSError:
            raise SystemExit(f'cannot read input {i}') from None
        except ValueError as error:
            raise SystemExit(f'input {i} - {error}') from None
        records.extend(dict(file=i, run=j, **stats)
                       for j, stats in enumerate(summarize(rows), 1))
    if not records:
        raise SystemExit('no office animation runs found')
    fields = dict.fromkeys(key for record in records for key in record)
    writer = csv.DictWriter(sys.stdout, fieldnames=list(fields), lineterminator='\n')
    writer.writeheader()
    writer.writerows(records)


if __name__ == '__main__':
    main(sys.argv[1:])
