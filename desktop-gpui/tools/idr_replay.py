"""Recount late-window decode gaps from a local Link-Recovery ZIP (Python 3.10+).

    python -B tools/idr_replay.py LumaPier-Link-Recovery.zip [--run x12]

Both decode completions must fall in the same [from_s, to_s) window.
Attribute each gap to the later frame. Medians use individual gaps or
individual frame durations. These historical traces do not identify why
an I frame was emitted or predict the effect of rejecting an upgrade.
"""
import argparse
import csv
import json
from io import TextIOWrapper
from itertools import pairwise
from statistics import median
from zipfile import BadZipFile, ZipFile


def late_frames(archive, run, start, end):
    with TextIOWrapper(archive.open(f'traces/{run}.csv'), encoding='utf-8-sig') as source:
        last = 0
        for row in csv.reader(source):
            if row[:1] != ['FRAME']:
                continue
            _, sent, received, decoded, size, kind = row
            sent, received, decoded = int(sent), int(received), int(decoded)
            if (not 0 <= sent <= received <= decoded or decoded < last
                    or int(size) <= 0 or kind not in ('I', 'P', 'J')):
                raise ValueError(f'invalid frame in {run}')
            last = decoded
            if start <= decoded < end:
                yield decoded, kind, received - sent, decoded - received


def threshold(gaps, worst, ms):
    selected = [g for g in gaps if g[0] > ms * 1000]
    counts = {kind: sum(g[1] == kind for g in selected) for kind in ('I', 'P', 'J')}

    def median_ms(index):
        return median(g[index] for g in selected) / 1000 if selected else None

    return dict(count=len(selected), runs=sum(gap > ms for gap in worst.values()),
                **counts, median_gap_ms=median_ms(0),
                median_sent_to_received_ms=median_ms(2),
                median_received_to_decoded_ms=median_ms(3))


def replay(path, run=None):
    gaps, worst = [], {}
    edges = 0
    with ZipFile(path) as archive, TextIOWrapper(
            archive.open('windows.csv'), encoding='utf-8-sig') as source:
        for window in csv.DictReader(source):
            name = window['run']
            if window['window'] != 'late' or (run and name != run.lower()):
                continue
            start, end = (round(float(window[k]) * 1_000_000) for k in ('from_s', 'to_s'))
            frames = list(late_frames(archive, name, start, end))
            if name in worst or len(frames) < 2 or len(frames) != int(window['decoded']):
                raise ValueError(f'duplicate or incomplete late window in {name}')
            pairs = [(b[0] - a[0], *b[1:]) for a, b in pairwise(frames)]
            # The historical aggregate also counts the two clipped boundary
            # waits. Neither has a complete pair of frames inside the window.
            clipped = (frames[0][0] - start, end - frames[-1][0])
            extra = sum(wait > 100_000 for wait in clipped)
            if sum(g[0] > 100_000 for g in pairs) + extra != int(window['gaps_over100']):
                raise ValueError(f'inconsistent gap count in {name}')
            edges += extra
            worst[name] = max(g[0] for g in pairs) / 1000
            gaps.extend(pairs)
    if not worst:
        raise ValueError('no matching late window')
    thresholds = {ms: threshold(gaps, worst, ms) for ms in (100, 200, 500, 1000)}
    return dict(runs=len(worst), intervals=len(gaps), over_ms=thresholds,
                boundary_over100=edges, over100_with_boundaries=thresholds[100]['count'] + edges,
                worst_gap_ms_by_run=worst)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive')
    parser.add_argument('--run', help='single run, e.g. x12')
    args = parser.parse_args()
    try:
        print(json.dumps(replay(args.archive, args.run), indent=2))
    except (BadZipFile, OSError, KeyError, ValueError, OverflowError, csv.Error) as error:
        parser.error(str(error))
