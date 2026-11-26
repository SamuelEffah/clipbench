//! suggest.py, clip_hook.py, clip_moments.py, clip_beat.py and clip_profile.py, step for step.
//! Every comparison, rounding and tie-break follows the Python so both give the same clips and scores.

use crate::text;
use crate::track::{slice_bounds, Track};

// suggest.py
const MIN_LEN: f64 = 8.0;
const MAX_LEN: f64 = 60.0;
const SHORT_MIN: f64 = 30.0;
const SHORT_MAX: f64 = 40.0;
const LENGTH_WEIGHT: f64 = 0.3;
const LENGTH_SPAN: f64 = 20.0;
const JOIN_GAP: f64 = 2.5;
const STRETCH_GAP: f64 = 6.0;
const SNAP_BEFORE: f64 = 1.2;
const SNAP_AFTER: f64 = 1.0;
const LEAD: f64 = 0.25;
const TAIL: f64 = 0.4;
const KEEP: usize = 10;
const JOIN_MAX_GAP: f64 = 90.0;
const JOIN_FROM: usize = 40;

// clip_hook.py
const HOOK_SECS: f64 = 3.0;
const OPENER: f64 = 0.5;
const START_ENERGY: f64 = 0.35;
const CUT: f64 = 0.15;
const CUT_BEFORE: f64 = 0.2;
const CUT_AFTER: f64 = 1.0;
const DEAD_AIR: f64 = 1.0;
const ONSET_SHARE: f64 = 0.35;
const ONSET_FLOOR: f64 = 40.0;
const SOUND_FLOOR: i64 = 60;

// clip_moments.py
const M_MIN_LEN: f64 = 8.0;
const M_MAX_LEN: f64 = 40.0;
const M_LENGTHS: [f64; 4] = [12.0, 20.0, 30.0, M_MAX_LEN];
const M_STEP: f64 = 2.0;
const M_KEEP: usize = 40;
const M_MAX_OVERLAP: f64 = 0.6;
const M_SNAP: f64 = 1.5;
const SPREAD_SHARE: f64 = 0.25;
const SUSTAIN_WEIGHT: f64 = 0.6;
const SHOT_BONUS: f64 = 0.1;
const GROW_TOLERANCE: f64 = 0.08;

// clip_beat.py
const ONSET_SPREAD: f64 = 1.0;
const BEAT_MIN_GAP: f64 = 0.25;

// clip_profile.py
const SPEECH_LED: f64 = 0.5;
const LITTLE_SPEECH: f64 = 0.25;
const VISUAL_CUTS: f64 = 6.0;
const STEADY_QUIET: f64 = 0.08;
const STEADY_SWING: f64 = 0.45;
const QUIET_BELOW: f64 = 0.2;

/// Python's max(a, b): the first unless the second is larger.
fn pmax(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}

/// Python's min(a, b): the first unless the second is smaller.
fn pmin(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}

/// Python's round(x, nd): correctly rounded, ties to even.
pub fn round_to(x: f64, nd: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    // Fast path: scale, round, scale back. Exact unless the scaled value sits within a hair of a half,
    // where the product's own rounding could tip it; those fall back to the correctly rounded decimal.
    let scale = [1.0, 10.0, 100.0, 1000.0, 10000.0][nd.min(4)];
    if nd <= 4 {
        let y = x * scale;
        if y.abs() < 1e15 {
            let frac = (y - y.trunc()).abs();
            if (frac - 0.5).abs() > 1e-9 * y.abs().max(1.0) {
                return y.round() / scale;
            }
        }
    }
    format!("{:.*}", nd, x).parse().unwrap_or(x)
}

/// Python's round(x) for a float.
pub fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// Python's sum() over floats: Neumaier-compensated from 3.12, plain left to right before.
pub fn float_sum(xs: impl Iterator<Item = f64>, compensated: bool) -> f64 {
    if !compensated {
        return xs.fold(0.0, |s, x| s + x);
    }
    let (mut f, mut c) = (0.0f64, 0.0f64);
    for x in xs {
        let t = f + x;
        if f.abs() >= x.abs() {
            c += (f - t) + x;
        } else {
            c += (x - t) + f;
        }
        f = t;
    }
    if c != 0.0 && c.is_finite() {
        f += c;
    }
    f
}

pub struct Cue {
    pub a: f64,
    pub b: f64,
    pub text: String,
    ends: bool,
    continues: bool,
    wording: text::LineWording,
    /// (clip_hook.opener, whether the first sentence continues one from before) for a clip opening on this line,
    /// when its first sentence ends inside the line.
    opening: Option<(f64, bool)>,
}

/// clip_hook.opener and opens_mid_thought(first_sentence) from the first sentence's length, words and last mark.
fn opening_of<I: Iterator<Item = char> + Clone>(
    chars: I,
    n: usize,
    count: usize,
    asks_or_shouts: bool,
) -> (f64, bool) {
    let first = text::stripped(chars).take(n);
    if text::continues_chars(first.clone()) {
        return (0.1, true);
    }
    let score = if asks_or_shouts || text::question_chars(first) {
        0.9
    } else {
        0.5
    };
    (
        pmax(
            0.0,
            score
                - if count > 20 {
                    0.3
                } else if count > 12 {
                    0.1
                } else {
                    0.0
                },
        ),
        false,
    )
}

impl Cue {
    pub fn new(a: f64, b: f64, text: String) -> Self {
        let ends = text::ends_sentence(&text);
        let continues = text::opens_mid_thought(&text);
        let wording = text::LineWording::new(&text);
        let opening = text::first_sentence_within(text.chars())
            .map(|(n, count, marked)| opening_of(text.chars(), n, count, marked));
        Cue {
            a,
            b,
            text,
            ends,
            continues,
            wording,
            opening,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Weights {
    pub energy: f64,
    pub wording: f64,
    pub hook: f64,
    pub motion: f64,
}

impl Weights {
    pub fn of(kind: &str) -> Weights {
        match kind {
            "speech" => Weights {
                energy: 0.6,
                wording: 1.0,
                hook: 0.25,
                motion: 0.0,
            },
            "visual" => Weights {
                energy: 1.0,
                wording: 0.3,
                hook: 0.3,
                motion: 1.0,
            },
            "audio" => Weights {
                energy: 1.0,
                wording: 0.4,
                hook: 0.3,
                motion: 0.4,
            },
            _ => Weights {
                energy: 0.8,
                wording: 0.8,
                hook: 0.25,
                motion: 0.4,
            },
        }
    }
}

/// Which subtitle lines a clip says: usually a run of neighbours, sometimes a picked set.
#[derive(Clone, Debug)]
pub enum Lines {
    Run(u32, u32), // first..last+1
    Picked(Vec<u32>),
}

impl Default for Lines {
    fn default() -> Self {
        Lines::Run(0, 0)
    }
}

impl Lines {
    pub fn iter(&self) -> LinesIter<'_> {
        match self {
            Lines::Run(a, b) => LinesIter::Run(*a..*b),
            Lines::Picked(v) => LinesIter::Picked(v.iter()),
        }
    }
    pub fn len(&self) -> usize {
        match self {
            Lines::Run(a, b) => (b - a) as usize,
            Lines::Picked(v) => v.len(),
        }
    }
    pub fn first(&self) -> Option<u32> {
        self.iter().next()
    }
}

#[derive(Clone)]
pub enum LinesIter<'a> {
    Run(std::ops::Range<u32>),
    Picked(std::slice::Iter<'a, u32>),
}

impl Iterator for LinesIter<'_> {
    type Item = u32;
    fn next(&mut self) -> Option<u32> {
        match self {
            LinesIter::Run(r) => r.next(),
            LinesIter::Picked(it) => it.next().copied(),
        }
    }
}

/// Up to two lines of context, kept inline.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    n: u8,
    k: [u32; 2],
}

impl Context {
    fn of(it: impl Iterator<Item = usize>) -> Self {
        let mut c = Context::default();
        for k in it {
            c.k[c.n as usize] = k as u32;
            c.n += 1;
        }
        c
    }
    pub fn lines(&self) -> Lines {
        Lines::Picked(self.k[..self.n as usize].to_vec())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Item {
    pub inn: f64,
    pub out: f64,
    /// The subtitle lines said in the clip; its text is them joined by spaces.
    pub lines: Lines,
    /// The two clips' lines of a joined pair, whose text is theirs with " … " between.
    pub pair_lines: Option<Box<(Lines, Lines)>>,
    /// Lines of context before and after, for the model.
    pub before: Context,
    pub after: Context,
    /// `Some` only for items found from the sound alone (they carry a "silent" key).
    pub silent: Option<bool>,
    pub why: String,
    pub parts: Vec<(&'static str, i64)>,
    pub score: f64,
    pub pieces: Option<[[f64; 2]; 2]>,
    pub length: Option<f64>,
    /// [in, out], filled in just before overlaps are checked
    span: [f64; 2],
}

impl Item {
    fn part(&self, key: &str) -> Option<i64> {
        self.parts.iter().find(|(k, _)| *k == key).map(|&(_, v)| v)
    }
    fn set_part(&mut self, key: &'static str, value: i64) {
        match self.parts.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.parts.push((key, value)),
        }
    }
}

pub struct Profile {
    pub kind: &'static str,
    pub speech: f64,
    pub cuts: f64,
    pub pace: i64,
    pub steady: bool,
}

/// One video's inputs, prepared once so it can be scored many times.
pub struct Video {
    pub cues: Vec<Cue>,
    pub duration: f64,
    pub scenes: Vec<f64>,
    /// scenes sorted (duplicates kept), as `sorted(scenes)`
    sorted_cuts: Vec<f64>,
    /// SceneIndex: unique times sorted, each with the position it first had in `scenes`
    scene_index: Vec<(f64, usize)>,
    pub peaks: Track,
    pub per_sec: f64,
    pub motion: Option<(Track, f64)>,
    pub compensated: bool,
    /// Subtitle starts and ends both never go back, as they do in a normal subtitle track.
    cues_in_order: bool,
    /// For a clip saying lines i, i+1, ...: its opening (as Cue::opening) and the line its first sentence ends on.
    run_opening: Vec<Option<(f64, bool, u32)>>,
}

impl Video {
    pub fn new(
        cues: Vec<Cue>,
        duration: f64,
        scenes: Vec<f64>,
        peaks: Vec<i64>,
        per_sec: f64,
        motion: Option<(Vec<i64>, f64)>,
        compensated: bool,
    ) -> Self {
        let mut sorted_cuts = scenes.clone();
        sorted_cuts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        // Stable sort by time keeps the first position of each repeated time at the front of its run.
        let mut scene_index: Vec<(f64, usize)> = scenes
            .iter()
            .copied()
            .enumerate()
            .map(|(i, t)| (t, i))
            .collect();
        scene_index.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        scene_index.dedup_by(|later, first| later.0 == first.0);
        let cues_in_order = cues
            .windows(2)
            .all(|w| w[0].a <= w[1].a && w[0].b <= w[1].b);
        Video {
            run_opening: Vec::new(),
            cues_in_order,
            cues,
            duration,
            scenes,
            sorted_cuts,
            scene_index,
            peaks: Track::new(peaks),
            per_sec,
            motion: motion
                .filter(|(v, _)| !v.is_empty())
                .map(|(v, ps)| (Track::new(v), ps)),
            compensated,
        }
        .with_run_openings()
    }

    /// A first sentence that runs over several lines is found once per starting line, looking up to 8 lines ahead.
    fn with_run_openings(mut self) -> Self {
        let n = self.cues.len();
        let mut found = Vec::with_capacity(n);
        for i in 0..n {
            if let Some((value, continues)) = self.cues[i].opening {
                found.push(Some((value, continues, i as u32)));
                continue;
            }
            // One pass over the next lines, noting which line each character came from.
            let ahead = Lines::Run(i as u32, n.min(i + 8) as u32);
            let tagged = ahead.iter().enumerate().flat_map(|(pos, k)| {
                (if pos > 0 { Some((' ', k)) } else { None })
                    .into_iter()
                    .chain(self.cues[k as usize].text.chars().map(move |c| (c, k)))
            });
            let mut it = tagged.skip_while(|&(c, _)| text::is_space(c)).peekable();
            let (mut len, mut count, mut in_word, mut hit) = (0usize, 0usize, false, None);
            while let Some((c, k)) = it.next() {
                len += 1;
                if text::is_space(c) {
                    in_word = false;
                    continue;
                }
                if !in_word {
                    in_word = true;
                    count += 1;
                }
                if text::ends_a_sentence(c) && it.peek().is_none_or(|&(p, _)| text::is_space(p)) {
                    let lines = Lines::Run(i as u32, k + 1);
                    let (value, continues) =
                        opening_of(self.chars(&lines), len, count, c == '?' || c == '!');
                    hit = Some((value, continues, k));
                    break;
                }
            }
            found.push(hit);
        }
        self.run_opening = found;
        self
    }

    // ---------- clip_profile.py ----------

    fn steady_sound(&self) -> bool {
        let p = &self.peaks.v;
        let n = p.len();
        if n < 100 {
            return false;
        }
        let mut sorted = p.clone();
        let k = (0.9 * n as f64) as usize;
        let (_, &mut top, _) = sorted.select_nth_unstable(k);
        if top <= 0 {
            return false;
        }
        let mean = self.peaks.sum(0, n) as f64 / n as f64;
        let swing = (float_sum(
            p.iter().map(|&v| (v as f64 - mean) * (v as f64 - mean)),
            self.compensated,
        ) / n as f64)
            .powf(0.5)
            / (if mean != 0.0 { mean } else { 1.0 });
        let bar = QUIET_BELOW * top as f64;
        let quiet = p.iter().filter(|&&v| (v as f64) < bar).count() as f64 / n as f64;
        quiet < STEADY_QUIET && swing < STEADY_SWING
    }

    pub fn profile(&self) -> Profile {
        if self.duration <= 0.0 {
            return Profile {
                kind: "audio",
                speech: 0.0,
                cuts: 0.0,
                pace: 0,
                steady: false,
            };
        }
        let spoken = float_sum(
            self.cues.iter().map(|c| pmax(0.0, c.b - c.a)),
            self.compensated,
        );
        let words: usize = self.cues.iter().map(|c| text::word_count(&c.text)).sum();
        let speech = pmin(1.0, spoken / self.duration);
        let cuts = self.scenes.len() as f64 / (self.duration / 60.0);
        let pace = if spoken != 0.0 {
            words as f64 / (spoken / 60.0)
        } else {
            0.0
        };
        let steady = self.steady_sound();
        let kind = if steady {
            if cuts >= VISUAL_CUTS {
                "visual"
            } else {
                "audio"
            }
        } else if speech >= SPEECH_LED {
            "speech"
        } else if speech < LITTLE_SPEECH {
            if cuts >= VISUAL_CUTS {
                "visual"
            } else {
                "audio"
            }
        } else {
            "mixed"
        };
        Profile {
            kind,
            speech: round_to(speech, 3),
            cuts: round_to(cuts, 2),
            pace: round_int(pace),
            steady,
        }
    }

    // ---------- track helpers ----------

    fn span(&self, track: &Track, per_sec: f64, start: f64, end: f64) -> (usize, usize) {
        slice_bounds(
            (start * per_sec) as i64,
            (end * per_sec) as i64,
            track.len(),
        )
    }

    /// suggest.loudness
    fn loudness(&self, start: f64, end: f64) -> (f64, f64) {
        let (a, b) = self.span(&self.peaks, self.per_sec, start, end);
        if a == b {
            return (0.0, 0.0);
        }
        let mean = self.peaks.sum(a, b) as f64 / (b - a) as f64 / 255.0;
        (mean, self.peaks.max(a, b) as f64 / 255.0 - mean)
    }

    /// clip_moments.strength
    fn strength(track: &Track, per_sec: f64, start: f64, end: f64) -> f64 {
        let (a, b) = slice_bounds(
            (start * per_sec) as i64,
            (end * per_sec) as i64,
            track.len(),
        );
        if a == b {
            return 0.0;
        }
        let n = (b - a) as f64;
        let mean = track.sum(a, b) as f64 / n;
        let top = track.max(a, b);
        // v >= top / 2  <=>  v >= ceil(top / 2) for integers
        let at_least = top.div_euclid(2) + top.rem_euclid(2);
        let active = track.count_at_least(a, b, at_least) as f64 / n;
        (mean + SPREAD_SHARE * (top as f64 - mean)) / 255.0
            * (1.0 - SUSTAIN_WEIGHT + SUSTAIN_WEIGHT * active)
    }

    /// clip_moments.level
    fn level(&self, start: f64, end: f64, motion_weight: f64) -> f64 {
        let sound = Self::strength(&self.peaks, self.per_sec, start, end);
        match &self.motion {
            Some((m, mps)) if motion_weight > 0.0 => {
                let moving = Self::strength(m, *mps, start, end);
                (sound + motion_weight * moving) / (1.0 + motion_weight)
            }
            _ => sound,
        }
    }

    // ---------- suggest.candidates ----------

    fn snap_scene(&self, time: f64, before: f64, after: f64) -> f64 {
        let times = &self.scene_index;
        let at = times.partition_point(|&(s, _)| s < time);
        let mut best: Option<(f64, usize)> = None;
        for i in [at.wrapping_sub(1), at] {
            if let Some(&(s, order)) = times.get(i) {
                if time - before <= s && s <= time + after {
                    let better = match best {
                        None => true,
                        Some((b, bo)) => {
                            let (d, bd) = ((s - time).abs(), (b - time).abs());
                            d < bd || (d == bd && order < bo)
                        }
                    };
                    if better {
                        best = Some((s, order));
                    }
                }
            }
        }
        best.map_or(time, |(s, _)| s)
    }

    fn candidates(&self, cues: &[Cue]) -> Vec<Item> {
        let mut found = Vec::new();
        let mut seen: std::collections::HashSet<(u64, u64)> = std::collections::HashSet::new();
        let bits = |x: f64| if x == 0.0 { 0u64 } else { x.to_bits() };
        let punctuated = cues.iter().any(|c| c.ends);
        let gap_for = |end: f64, a: f64| {
            if end - a >= SHORT_MIN {
                JOIN_GAP
            } else {
                STRETCH_GAP
            }
        };
        for i in 0..cues.len() {
            let a = cues[i].a;
            if i > 0 && a - cues[i - 1].b <= JOIN_GAP && !cues[i - 1].ends && punctuated {
                continue;
            }
            let mut ends: Vec<(usize, f64)> = Vec::new();
            let mut end = a;
            let mut last: Option<(usize, f64)> = None;
            for j in i..cues.len() {
                let (start, stop) = (cues[j].a, cues[j].b);
                if (start - end > gap_for(end, a) && j > i) || stop - a > SHORT_MAX + 2.0 {
                    break;
                }
                end = pmax(end, stop);
                last = Some((j, end));
                let pause = j + 1 == cues.len() || cues[j + 1].a - end > gap_for(end, a);
                if end - a >= MIN_LEN && (cues[j].ends || pause) {
                    ends.push((j, end));
                }
            }
            if ends.is_empty() {
                if let Some(l) = last {
                    if l.1 - a >= MIN_LEN {
                        ends.push(l);
                    }
                }
            }
            if ends.is_empty() {
                continue;
            }
            let last_end = *ends.last().unwrap();
            let second = ends
                .iter()
                .copied()
                .find(|x| x.1 - a >= 20.0)
                .unwrap_or(last_end);
            let third = ends
                .iter()
                .copied()
                .find(|x| SHORT_MIN <= x.1 - a && x.1 - a <= SHORT_MAX)
                .unwrap_or_else(|| {
                    ends.iter()
                        .copied()
                        .find(|x| x.1 - a >= SHORT_MIN)
                        .unwrap_or(last_end)
                });
            for (j, end) in [ends[0], second, third, last_end] {
                let start = pmax(
                    0.0,
                    pmin(a, self.snap_scene(pmax(0.0, a - LEAD), SNAP_BEFORE, 0.4)),
                );
                let stop = pmin(
                    self.duration,
                    pmax(
                        end,
                        self.snap_scene(pmin(self.duration, end + TAIL), 0.4, SNAP_AFTER),
                    ),
                );
                let key = (round_to(start, 2), round_to(stop, 2));
                let seen_key = (bits(key.0), bits(key.1));
                if seen.contains(&seen_key)
                    || !(MIN_LEN <= stop - start && stop - start <= MAX_LEN + 2.0)
                {
                    continue;
                }
                seen.insert(seen_key);
                found.push(Item {
                    inn: key.0,
                    out: key.1,
                    lines: Lines::Run(i as u32, j as u32 + 1),
                    before: Context::of(
                        (i.saturating_sub(2)..i).filter(|&k| a - cues[k].b <= 10.0),
                    ),
                    after: Context::of(
                        (j + 1..cues.len().min(j + 3)).filter(|&k| cues[k].a - end <= 10.0),
                    ),
                    ..Default::default()
                });
            }
        }
        found
    }

    // ---------- clip_hook.py ----------

    fn tighten(&self, item: Item, cues: &[Cue]) -> Item {
        let lo = (item.inn * self.per_sec) as i64;
        let (a, b) = slice_bounds(lo, lo + (HOOK_SECS * self.per_sec) as i64, self.peaks.len());
        if a == b {
            return item;
        }
        let window = &self.peaks.v[a..b];
        let top = self.peaks.max(a, b);
        if top < SOUND_FLOOR {
            return item;
        }
        let bar = pmax(ONSET_FLOOR, ONSET_SHARE * top as f64);
        let first = window.iter().position(|&p| p as f64 >= bar).unwrap_or(0);
        let onset = first as f64 / self.per_sec;
        if onset < DEAD_AIR {
            return item;
        }
        let start = item.inn + onset - LEAD;
        if item.out - start < MIN_LEN || cues.iter().any(|c| c.a < start && c.b > item.inn) {
            return item;
        }
        Item {
            inn: round_to(start, 2),
            ..item
        }
    }

    fn better_start(&self, item: &Item, cues: &[Cue]) -> Option<Item> {
        if !self.first_continues(&item.lines) {
            return None;
        }
        let inside: Vec<usize> =
            if self.cues_in_order && std::ptr::eq(cues.as_ptr(), self.cues.as_ptr()) {
                // Starts and ends both rise, so the lines inside are one run: find its two ends.
                let lo = cues.partition_point(|c| c.a < item.inn);
                let hi = cues.partition_point(|c| c.b <= item.out + 0.01);
                (lo..hi.max(lo)).collect()
            } else {
                (0..cues.len())
                    .filter(|&i| cues[i].a >= item.inn && cues[i].b <= item.out + 0.01)
                    .collect()
            };
        for w in inside.windows(2) {
            let (prev, i) = (w[0], w[1]);
            let start = cues[i].a;
            if !cues[prev].ends || cues[i].continues {
                continue;
            }
            if item.out - start < MIN_LEN {
                return None;
            }
            let said: Vec<u32> = inside
                .iter()
                .filter(|&&j| j >= i)
                .map(|&j| j as u32)
                .collect();
            let lines = match (said.first(), said.last()) {
                (Some(&f), Some(&l)) if (l - f) as usize + 1 == said.len() => Lines::Run(f, l + 1),
                _ => Lines::Picked(said),
            };
            return Some(Item {
                inn: round_to(pmax(0.0, start - LEAD), 2),
                lines,
                ..item.clone()
            });
        }
        None
    }

    /// The text of these lines joined by spaces, one character at a time.
    pub fn chars<'a>(&'a self, lines: &'a Lines) -> impl Iterator<Item = char> + Clone + 'a {
        lines.iter().enumerate().flat_map(move |(n, k)| {
            (if n > 0 { Some(' ') } else { None })
                .into_iter()
                .chain(self.cues[k as usize].text.chars())
        })
    }

    pub fn text_of(&self, item: &Item) -> String {
        match &item.pair_lines {
            Some(p) => format!("{} … {}", self.join(&p.0), self.join(&p.1)),
            None => self.join(&item.lines),
        }
    }

    pub fn join(&self, lines: &Lines) -> String {
        let mut out = String::new();
        for (n, k) in lines.iter().enumerate() {
            if n > 0 {
                out.push(' ');
            }
            out.push_str(&self.cues[k as usize].text);
        }
        out
    }

    fn has_text(&self, item: &Item) -> bool {
        match &item.pair_lines {
            Some(_) => true,
            None => {
                item.lines.len() > 1
                    || item
                        .lines
                        .first()
                        .is_some_and(|k| !self.cues[k as usize].text.is_empty())
            }
        }
    }

    /// (clip_hook.opener(text), clip_hook.opens_mid_thought(clip_hook.first_sentence(text)))
    fn opening(&self, lines: &Lines) -> (f64, bool) {
        if let Some(found) = lines.first().and_then(|k| self.cues[k as usize].opening) {
            return found;
        }
        if let Lines::Run(a, b) = *lines {
            if let Some(Some((value, continues, ends_on))) = self.run_opening.get(a as usize) {
                if *ends_on < b {
                    return (*value, *continues);
                }
            }
        }
        let chars = self.chars(lines);
        let (n, count, marked) = text::first_sentence_info(chars.clone());
        opening_of(chars, n, count, marked)
    }

    fn first_continues(&self, lines: &Lines) -> bool {
        self.opening(lines).1
    }

    fn opener(&self, lines: &Lines) -> f64 {
        self.opening(lines).0
    }

    fn start_energy(&self, start: f64) -> f64 {
        let lo = (start * self.per_sec) as i64;
        let n = self.peaks.len();
        let (a, b) = slice_bounds(lo, lo + (HOOK_SECS * self.per_sec) as i64, n);
        if a == b {
            return 0.5;
        }
        let mean = self.peaks.sum(a, b) as f64 / (b - a) as f64 / 255.0;
        let (c, d) = slice_bounds(lo, lo + (30.0 * self.per_sec) as i64, n);
        let overall = self.peaks.sum(c, d) as f64 / (d - c) as f64 / 255.0;
        0.5 * pmin(1.0, mean / pmax(overall, 0.05) / 1.5) + 0.5 * mean
    }

    fn cut_at_start(&self, start: f64) -> f64 {
        let cuts = &self.sorted_cuts;
        let at = cuts.partition_point(|&s| s < start - CUT_BEFORE);
        if at < cuts.len() && cuts[at] <= start + CUT_AFTER {
            1.0
        } else {
            0.0
        }
    }

    fn hook(&self, item: &Item) -> f64 {
        pmin(
            1.0,
            pmax(
                0.0,
                OPENER * self.opener(&item.lines)
                    + START_ENERGY * self.start_energy(item.inn)
                    + CUT * self.cut_at_start(item.inn),
            ),
        )
    }

    // ---------- suggest.wording / heuristic / score_item ----------

    fn wording(&self, lines: &Lines) -> f64 {
        let st = text::joined_wording(lines.iter().map(|k| &self.cues[k as usize].wording));
        if st.words == 0 {
            return 0.0;
        }
        let marks =
            (st.bangs as f64 * 1.0 + st.asks as f64 * 0.8) / pmax(1.0, st.words as f64 / 8.0);
        let short = st.short as f64 / pmax(1.0, st.sentences as f64);
        let opener = if text::punchy_chars(self.chars(lines)) {
            0.3
        } else {
            0.0
        };
        pmin(1.0, marks * 0.5 + short * 0.4 + opener)
    }

    fn heuristic(&self, item: &mut Item, w: &Weights) -> f64 {
        let (mean, spread) = self.loudness(item.inn, item.out);
        let punch = self.wording(&item.lines);
        let loud = mean * 0.5 + spread * 0.9;
        item.why = if mean + spread > 0.6 && punch > 0.4 {
            "Loud and punchy"
        } else if mean + spread > 0.6 {
            "Loud moment"
        } else if punch > 0.4 {
            "Punchy lines"
        } else {
            "Dialogue"
        }
        .to_string();
        item.parts = vec![
            ("energy", round_int(pmin(1.0, loud) * 100.0)),
            ("words", round_int(punch * 100.0)),
        ];
        pmin(
            1.0,
            (w.energy * loud + w.wording * punch * 0.8) / (1.6 * (w.energy + w.wording) / 2.0),
        )
    }

    fn score_item(&self, item: &mut Item, w: &Weights) {
        let moves = w.motion;
        let mut base = self.heuristic(item, w);
        let opening = self.hook(item);
        item.set_part("hook", round_int(opening * 100.0));
        let mut moving: Option<f64> = None;
        if let Some((m, mps)) = &self.motion {
            let mv = Self::strength(m, *mps, item.inn, item.out);
            item.set_part("motion", round_int(mv * 100.0));
            base = (base + moves * mv) / (1.0 + moves);
            moving = Some(mv);
        }
        item.score = base * (1.0 - w.hook) + opening * w.hook;
        if item.silent == Some(true) {
            let heard = Self::strength(&self.peaks, self.per_sec, item.inn, item.out);
            let level = self.level(item.inn, item.out, moves);
            item.score = level * (1.0 - w.hook) + opening * w.hook;
            item.why = if heard > 0.7 {
                "Loud moment"
            } else if moving.is_some_and(|m| m > 0.7) {
                "Busy moment"
            } else {
                "Steady sound"
            }
            .to_string();
        }
    }

    // ---------- clip_beat.onsets / clip_moments.windows ----------

    fn onsets(&self) -> Vec<f64> {
        let p = &self.peaks.v;
        if p.len() < 3 {
            return vec![];
        }
        let jumps: Vec<i64> = (1..p.len()).map(|i| (p[i] - p[i - 1]).max(0)).collect();
        let n = jumps.len() as f64;
        let mean = jumps.iter().sum::<i64>() as f64 / n;
        let spread = (float_sum(
            jumps.iter().map(|&j| (j as f64 - mean) * (j as f64 - mean)),
            self.compensated,
        ) / n)
            .powf(0.5);
        let floor = mean + ONSET_SPREAD * spread;
        let mut found: Vec<f64> = Vec::new();
        for (i, &jump) in jumps.iter().enumerate() {
            let j = jump as f64;
            if j <= floor
                || (i > 0 && jumps[i - 1] > jump)
                || (i + 1 < jumps.len() && jumps[i + 1] > jump)
            {
                continue;
            }
            let at = (i + 1) as f64 / self.per_sec;
            if let Some(&last) = found.last() {
                if at - last < BEAT_MIN_GAP {
                    continue;
                }
            }
            found.push(round_to(at, 3));
        }
        found
    }

    fn snap_near(time: f64, cuts: &[f64]) -> f64 {
        let at = cuts.partition_point(|&c| c < time);
        let mut best: Option<f64> = None;
        for i in [at.wrapping_sub(1), at] {
            if let Some(&c) = cuts.get(i) {
                if (c - time).abs() <= M_SNAP
                    && best.is_none_or(|b| (c - time).abs() < (b - time).abs())
                {
                    best = Some(c);
                }
            }
        }
        best.unwrap_or(time)
    }

    fn edge(time: f64, cuts: &[f64], beats: &[f64]) -> f64 {
        let cut = Self::snap_near(time, cuts);
        if cut != time || beats.is_empty() {
            cut
        } else {
            Self::snap_near(time, beats)
        }
    }

    fn overlap(a: (f64, f64), b: (f64, f64)) -> f64 {
        let shared = pmin(a.1, b.1) - pmax(a.0, b.0);
        pmax(0.0, shared) / pmin(a.1 - a.0, b.1 - b.0)
    }

    fn windows(&self, cues: &[Cue], motion_weight: f64, beats: &[f64]) -> Vec<Item> {
        let duration = self.duration;
        if duration < M_MIN_LEN || self.peaks.len() == 0 {
            return vec![];
        }
        let cuts = &self.sorted_cuts;
        let mut hits = beats.to_vec();
        hits.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut lengths: Vec<f64> = M_LENGTHS
            .iter()
            .copied()
            .filter(|&n| n <= duration)
            .collect();
        if lengths.is_empty() {
            lengths.push(duration);
        }
        let mut scored: Vec<(f64, f64, f64)> = Vec::new();
        for &length in &lengths {
            let mut start = 0.0;
            while start + length <= duration + 1e-6 {
                scored.push((start, start + length, 0.0));
                start += M_STEP;
            }
        }
        let mut shots = Vec::with_capacity(cuts.len() + 2);
        shots.push(0.0);
        shots.extend_from_slice(cuts);
        shots.push(duration);
        for w in shots.windows(2) {
            if M_MIN_LEN <= w[1] - w[0] && w[1] - w[0] <= M_MAX_LEN {
                scored.push((w[0], w[1], SHOT_BONUS));
            }
        }
        let mut rated: Vec<(f64, f64, f64)> = scored
            .iter()
            .map(|&(a, b, bonus)| (round_to(self.level(a, b, motion_weight) + bonus, 2), a, b))
            .collect();
        rated.sort_by(|x, y| {
            (-x.0, -(x.2 - x.1))
                .partial_cmp(&(-y.0, -(y.2 - y.1)))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut kept: Vec<(Item, f64)> = Vec::new();
        for &(rate, a, b) in &rated {
            let a = pmax(0.0, Self::edge(a, cuts, &hits));
            let b = pmin(duration, Self::edge(b, cuts, &hits));
            if !(M_MIN_LEN <= b - a && b - a <= M_MAX_LEN + 2.0) {
                continue;
            }
            let found = (round_to(a, 2), round_to(b, 2));
            let said: Vec<u32> = (0..cues.len())
                .filter(|&k| cues[k].a >= a - 0.01 && cues[k].b <= b + 0.01)
                .map(|k| k as u32)
                .collect();
            let clip = Item {
                inn: found.0,
                out: found.1,
                silent: Some(said.is_empty()),
                lines: Lines::Picked(said),
                ..Default::default()
            };
            let inside: Vec<usize> = kept
                .iter()
                .enumerate()
                .filter(|(_, (k, r))| {
                    found.0 <= k.inn && k.out <= found.1 && rate >= r * (1.0 - GROW_TOLERANCE)
                })
                .map(|(i, _)| i)
                .collect();
            if !inside.is_empty() {
                let keep_at = inside[0];
                let rest: Vec<(Item, f64)> = kept
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !inside.contains(i))
                    .map(|(_, kr)| kr.clone())
                    .collect();
                if !rest
                    .iter()
                    .any(|(k, _)| Self::overlap(found, (k.inn, k.out)) > M_MAX_OVERLAP)
                {
                    let best = inside
                        .iter()
                        .map(|&i| kept[i].1)
                        .fold(f64::NEG_INFINITY, pmax);
                    let mut next = rest[..keep_at].to_vec();
                    next.push((clip, best));
                    next.extend_from_slice(&rest[keep_at..]);
                    kept = next;
                    continue;
                }
            }
            if kept
                .iter()
                .any(|(k, _)| Self::overlap(found, (k.inn, k.out)) > M_MAX_OVERLAP)
            {
                continue;
            }
            kept.push((clip, rate));
            if kept.len() == M_KEEP {
                break;
            }
        }
        kept.into_iter().map(|(k, _)| k).collect()
    }

    // ---------- suggest.suggest ----------

    /// Every candidate scored, with the length penalty applied: `items` in suggest.suggest just before the model.
    pub fn items(&self, kind: &str, steady: bool) -> Vec<Item> {
        let w = Weights::of(kind);
        let no_cues: Vec<Cue> = Vec::new();
        let cues: &[Cue] = if steady { &no_cues } else { &self.cues };
        let mut items: Vec<Item> = self
            .candidates(cues)
            .into_iter()
            .map(|it| self.tighten(it, cues))
            .collect();
        let alts: Vec<Item> = items
            .iter()
            .filter_map(|it| self.better_start(it, cues))
            .collect();
        items.extend(alts);
        if kind != "speech" {
            let beats = if steady { self.onsets() } else { vec![] };
            items.extend(self.windows(cues, w.motion, &beats));
        }
        for it in items.iter_mut() {
            self.score_item(it, &w);
        }
        for it in items.iter_mut() {
            it.score *= length_fit(it.out - it.inn);
        }
        items
    }

    pub fn suggest(&self, kind: &str, steady: bool) -> Vec<Item> {
        self.finished(self.items(kind, steady))
    }

    fn joined(&self, items: &[Item]) -> Vec<Item> {
        let mut short: Vec<&Item> = items
            .iter()
            .filter(|it| self.has_text(it) && it.out - it.inn < SHORT_MIN)
            .collect();
        short.sort_by(|a, b| by_score_desc(a, b));
        short.truncate(JOIN_FROM);
        short.sort_by(|a, b| {
            a.inn
                .partial_cmp(&b.inn)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut found = Vec::new();
        for (i, a) in short.iter().enumerate() {
            for b in &short[i + 1..] {
                let gap = b.inn - a.out;
                if gap > JOIN_MAX_GAP {
                    break;
                }
                let kept = (a.out - a.inn) + (b.out - b.inn);
                if gap <= 0.0 || !(SHORT_MIN <= kept && kept <= SHORT_MAX) {
                    continue;
                }
                let (la, lb) = (a.out - a.inn, b.out - b.inn);
                let score = (unpenalized(a) * la + unpenalized(b) * lb) / kept * length_fit(kept);
                let best = if b.score > a.score { b } else { a };
                let parts = a
                    .parts
                    .iter()
                    .filter_map(|&(k, va)| {
                        b.part(k)
                            .map(|vb| (k, round_int((va as f64 * la + vb as f64 * lb) / kept)))
                    })
                    .collect();
                found.push(Item {
                    inn: a.inn,
                    out: b.out,
                    pieces: Some([[a.inn, a.out], [b.inn, b.out]]),
                    length: Some(round_to(kept, 2)),
                    pair_lines: Some(Box::new((a.lines.clone(), b.lines.clone()))),
                    why: best.why.clone(),
                    parts,
                    score,
                    ..Default::default()
                });
            }
        }
        found
    }

    /// suggest.finished with no model scores.
    pub fn finished(&self, mut items: Vec<Item>) -> Vec<Item> {
        let pairs = self.joined(&items);
        items.extend(pairs);
        for it in items.iter_mut() {
            it.score = round_to(it.score, 3);
        }
        spread_out(items, KEEP)
    }
}

pub fn length_fit(length: f64) -> f64 {
    let gap = pmax(pmax(SHORT_MIN - length, length - SHORT_MAX), 0.0);
    1.0 - LENGTH_WEIGHT * pmin(1.0, gap / LENGTH_SPAN)
}

fn unpenalized(it: &Item) -> f64 {
    it.score / length_fit(it.out - it.inn)
}

fn by_score_desc(a: &Item, b: &Item) -> std::cmp::Ordering {
    (-a.score)
        .partial_cmp(&-b.score)
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn pieces(it: &Item) -> &[[f64; 2]] {
    match &it.pieces {
        Some(p) => &p[..],
        None => std::slice::from_ref(&it.span),
    }
}

fn collide(a: &Item, b: &Item) -> bool {
    if a.pieces.is_some() != b.pieces.is_some() {
        return false;
    }
    let (pa, pb) = (pieces(a), pieces(b));
    pa.iter()
        .any(|x| pb.iter().any(|y| x[0] < y[1] && y[0] < x[1]))
}

fn spread_out(mut items: Vec<Item>, keep: usize) -> Vec<Item> {
    for it in items.iter_mut() {
        it.span = [it.inn, it.out];
    }
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| by_score_desc(&items[a], &items[b]));
    let mut chosen: Vec<usize> = Vec::new();
    for i in order {
        if !chosen.iter().any(|&c| collide(&items[i], &items[c])) {
            chosen.push(i);
        }
        if chosen.len() == keep {
            break;
        }
    }
    let mut slots: Vec<Option<Item>> = items.into_iter().map(Some).collect();
    chosen
        .into_iter()
        .map(|i| slots[i].take().unwrap())
        .collect()
}
