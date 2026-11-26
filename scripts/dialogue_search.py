"""Search what is said across every video that has English subtitles, and frame each hit as a clip that starts and ends on a scene cut."""
import re
from bisect import bisect_right
from collections import OrderedDict
import threading

import suggest

MIN_QUERY = 2
MAX_RESULTS = 40
SPLIT_GAP = 1.5
LEAD = 0.3
TAIL = 0.5
SNAP_BEFORE = 1.0
SNAP_AFTER = 1.0
MIN_LEN = 1.5
NOISE = re.compile(r"[^\w\s]|_")


def normalize(text):
    return " ".join(NOISE.sub("", text.lower().replace("’", "'").replace("'", "")).split())


PREPARED_LIMIT = 2000  # videos whose cleaned-up lines are kept between searches
_prepared = OrderedDict()
_prepared_lock = threading.Lock()


def _key(cues):
    return tuple(tuple(c) for c in cues)


def prepared(key):
    """A video's lines as cleaned up by an earlier search that read them all, or None: (each line normalized, all of
    them in one string, where each line starts in it)."""
    with _prepared_lock:
        found = _prepared.get(key)
        if found is not None:
            _prepared.move_to_end(key)
        return found


def _keep(key, cues, lines):
    """Keep the normalized lines for later searches. Neighbours close enough to be matched across are joined by a
    space, others by a newline, which no query can hold."""
    parts, starts, at = [], [], 0
    for i, line in enumerate(lines):
        starts.append(at)
        parts.append(line)
        at += len(line)
        if i + 1 < len(lines):
            parts.append(" " if cues[i + 1][0] - cues[i][1] <= SPLIT_GAP else "\n")
            at += 1
    with _prepared_lock:
        _prepared[key] = (lines, "".join(parts), starts)
        while len(_prepared) > PREPARED_LIMIT:
            _prepared.popitem(last=False)


def _touched(joined, starts, wanted):
    """The lines any occurrence of `wanted` in the joined text touches, in order: every line a match can start on."""
    found, pos = set(), joined.find(wanted)
    while pos != -1:
        first = bisect_right(starts, pos) - 1
        last = bisect_right(starts, pos + len(wanted) - 1) - 1
        found.update(range(first, last + 1))
        pos = joined.find(wanted, pos + 1)
    return sorted(found)


def hits(cues, query):
    """(from, to, text) for each place the words are said in order, inside one line or across two that follow each other closely."""
    return list(_hits(cues, query))


def _hits(cues, query):
    """Yield matches as needed so a result limit can stop the scan early."""
    wanted = normalize(query)
    if not wanted or not cues:
        return
    key = _key(cues)
    ready = prepared(key)
    if ready is not None:
        yield from _hits_prepared(cues, wanted, *ready)
        return
    # First search of these lines: read them in order, and keep what was normalized if the search reads to the end.
    lines = [None] * len(cues)
    last = -1
    split_query = " " in wanted
    for i, (a, b, text) in enumerate(cues):
        if i <= last:
            continue
        current = lines[i] if lines[i] is not None else normalize(text)
        lines[i] = current
        if wanted in current:
            yield a, b, text
            continue
        # A single normalized word cannot cross the space between subtitle lines.
        if not split_query:
            continue
        nxt = cues[i + 1] if i + 1 < len(cues) else None
        if nxt and nxt[0] - b <= SPLIT_GAP:
            if lines[i + 1] is None:
                lines[i + 1] = normalize(nxt[2])
            if wanted in f"{current} {lines[i + 1]}" and wanted not in lines[i + 1]:
                yield a, nxt[1], f"{text} {nxt[2]}"
                last = i + 1
    _keep(key, cues, [line if line is not None else normalize(c[2]) for line, c in zip(lines, cues)])


def _hits_prepared(cues, wanted, lines, joined, starts):
    """The same matches from lines normalized before: only lines the query turns up on in the joined text are looked
    at, since a line it is nowhere near can neither hold it nor start a match across two lines."""
    last = -1
    split_query = " " in wanted
    for i in _touched(joined, starts, wanted):
        if i <= last:
            continue
        a, b, text = cues[i]
        current = lines[i]
        if wanted in current:
            yield a, b, text
            continue
        if not split_query:
            continue
        nxt = cues[i + 1] if i + 1 < len(cues) else None
        if nxt and nxt[0] - b <= SPLIT_GAP:
            if wanted in f"{current} {lines[i + 1]}" and wanted not in lines[i + 1]:
                yield a, nxt[1], f"{text} {nxt[2]}"
                last = i + 1


def frame(a, b, scenes, duration):
    """The clip around a spoken line: a little air either side, pulled onto a scene cut when one is close. Also whether a cut was used."""
    start = suggest.snap(max(0.0, a - LEAD), scenes, SNAP_BEFORE, LEAD)
    stop = suggest.snap(min(duration, b + TAIL), scenes, TAIL, SNAP_AFTER)
    snapped = start != max(0.0, a - LEAD) or stop != min(duration, b + TAIL)
    if stop - start < MIN_LEN:
        start, stop, snapped = max(0.0, a - LEAD), min(duration, b + TAIL), False
    return round(start, 2), round(stop, 2), snapped


def search(videos, query, limit=MAX_RESULTS):
    """Hits as [{vid, name, path, in, out, at, text, cut}], earliest episode time first within each video.
    `videos` is [(vid, name, path, duration, cues, scenes)]; a video with no cues is skipped."""
    out = []
    for vid, name, path, duration, cues, scenes in videos:
        scene_index = None
        for a, b, text in _hits(cues or [], query):
            if scene_index is None:
                scene_index = suggest.SceneIndex(scenes or [])
            start, stop, cut = frame(a, b, scene_index, duration)
            out.append({"vid": vid, "name": name, "path": path, "in": start, "out": stop, "at": round(a, 2), "text": text, "cut": cut})
            if len(out) >= limit:
                return out
    return out
