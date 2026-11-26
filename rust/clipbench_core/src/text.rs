//! The few regular expressions scoring uses, written out by hand so they behave exactly like Python's `re` on str.

/// Python's `str.isspace()`, which is also what `\s` and `str.split()` use.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's `\w`: letters, digits and the underscore.
pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// `len(s.split())`
pub fn word_count(s: &str) -> usize {
    s.split(is_space).filter(|w| !w.is_empty()).count()
}

const SENTENCE_END: [char; 4] = ['.', '!', '?', '…'];

pub fn ends_a_sentence(c: char) -> bool {
    SENTENCE_END.contains(&c)
}
const CLOSERS: [char; 4] = ['"', '\'', ')', ']'];

fn ends_sentence_at_end(s: &str) -> bool {
    s.trim_end_matches(&CLOSERS[..])
        .ends_with(&SENTENCE_END[..])
}

/// `ENDS_SENTENCE.search(text)` for `[.!?…]["')\]]*$`. `$` also matches just before a final newline.
pub fn ends_sentence(text: &str) -> bool {
    ends_sentence_at_end(text) || text.strip_suffix('\n').is_some_and(ends_sentence_at_end)
}

/// `FIRST_SENTENCE.match(text.strip())` (`^.*?[.!?…](?=\s|$)`, DOTALL), else the stripped text.
pub fn first_sentence(text: &str) -> &str {
    let s = strip(text);
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if SENTENCE_END.contains(&c) {
            match it.peek() {
                None => return s,
                Some(&(_, n)) if is_space(n) => return &s[..i + c.len_utf8()],
                _ => {}
            }
        }
    }
    s
}

fn fold(c: char) -> char {
    match c {
        '\u{17f}' => 's',             // ſ folds to s under re.IGNORECASE
        '\u{212a}' => 'k',            // Kelvin sign
        '\u{130}' | '\u{131}' => 'i', // İ and ı match i
        _ => c.to_ascii_lowercase(),
    }
}

/// `^\W*(w1|w2|...)\b`, case-insensitive, optionally followed by `(?!['’])`.
fn opens_with(text: &str, words: &[&str], no_apostrophe_after: bool) -> bool {
    let rest = text.trim_start_matches(|c: char| !is_word(c));
    words.iter().any(|w| {
        let mut chars = rest.chars();
        for wc in w.chars() {
            match chars.next() {
                Some(c) if fold(c) == wc => {}
                _ => return false,
            }
        }
        match chars.next() {
            None => true,
            Some(n) => !is_word(n) && !(no_apostrophe_after && (n == '\'' || n == '’')),
        }
    })
}

const CONTINUES: [&str; 13] = [
    "and", "but", "so", "because", "which", "then", "also", "or", "that", "anyway", "yet", "well",
    "cause",
];
const QUESTION: [&str; 21] = [
    "what", "why", "how", "who", "where", "when", "did", "do", "does", "is", "are", "can", "could",
    "would", "wait", "stop", "look", "no", "don't", "never", "you",
];
const PUNCHY_OPENER: [&str; 10] = [
    "what", "why", "how", "who", "you", "i", "don't", "no", "stop", "wait",
];

/// clip_hook.opens_mid_thought
pub fn opens_mid_thought(text: &str) -> bool {
    opens_with(text, &CONTINUES, true)
}

/// clip_hook.QUESTION.match
pub fn opens_with_question(text: &str) -> bool {
    opens_with(text, &QUESTION, false)
}

/// The opener test inside suggest.wording
pub fn punchy_opener(text: &str) -> bool {
    opens_with(text, &PUNCHY_OPENER, false)
}

/// Number of non-empty pieces of `re.split(r"(?<=[.!?…])\s+", text)`, each with how many words it has.
pub fn sentence_word_counts(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut piece_start = 0;
    let mut prev: Option<char> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if is_space(c) && prev.is_some_and(|p| SENTENCE_END.contains(&p)) {
            let piece = &text[piece_start..i];
            if !piece.is_empty() {
                out.push(word_count(piece));
            }
            let mut end = i + c.len_utf8();
            while let Some(&(j, n)) = chars.peek() {
                if !is_space(n) {
                    break;
                }
                end = j + n.len_utf8();
                chars.next();
            }
            piece_start = end;
            prev = None;
            continue;
        }
        prev = Some(c);
    }
    let piece = &text[piece_start..];
    if !piece.is_empty() {
        out.push(word_count(piece));
    }
    out
}

/// The last `n` characters of `s` (Python `s[-n:]`).
pub fn last_chars(s: &str, n: usize) -> String {
    let count = s.chars().count();
    s.chars().skip(count.saturating_sub(n)).collect()
}

/// The first `n` characters of `s` (Python `s[:n]`).
pub fn first_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Everything suggest.wording reads from a text, in one pass:
/// (len(text.split()), text.count("!"), text.count("?"), sentences, sentences of six words or fewer)
/// where the sentences are the non-empty pieces of `re.split(r"(?<=[.!?…])\s+", text)`.
pub struct WordingStats {
    pub words: usize,
    pub bangs: usize,
    pub asks: usize,
    pub sentences: usize,
    pub short: usize,
}

#[inline]
fn space_fast(c: char) -> bool {
    if c.is_ascii() {
        matches!(
            c,
            ' ' | '\t' | '\n' | '\r' | '\u{0b}' | '\u{0c}' | '\u{1c}'..='\u{1f}'
        )
    } else {
        c.is_whitespace()
    }
}

pub fn wording_stats(text: &str) -> WordingStats {
    let mut st = WordingStats {
        words: 0,
        bangs: 0,
        asks: 0,
        sentences: 0,
        short: 0,
    };
    let (mut piece_nonempty, mut piece_words, mut in_word, mut skipping) =
        (false, 0usize, false, false);
    let mut prev_end = false;
    for c in text.chars() {
        if space_fast(c) {
            if skipping {
                continue;
            }
            if prev_end {
                // The whitespace after a sentence end is the split: close the piece, swallow the run.
                if piece_nonempty {
                    st.sentences += 1;
                    st.short += (piece_words <= 6) as usize;
                }
                piece_nonempty = false;
                piece_words = 0;
                skipping = true;
            } else {
                piece_nonempty = true;
            }
            in_word = false;
            prev_end = false;
            continue;
        }
        skipping = false;
        piece_nonempty = true;
        if !in_word {
            in_word = true;
            st.words += 1;
            piece_words += 1;
        }
        match c {
            '!' => st.bangs += 1,
            '?' => st.asks += 1,
            _ => {}
        }
        prev_end = SENTENCE_END.contains(&c);
    }
    if piece_nonempty {
        st.sentences += 1;
        st.short += (piece_words <= 6) as usize;
    }
    st
}

// ---------- Text made of subtitle lines joined by single spaces, read without building it ----------

/// Scanner state for the sentence split in suggest.wording, as it stands where a line begins.
/// 0 = start of text, 1 = inside a whitespace run that follows a sentence end, 2.. = in a piece holding (n-2) words (7 = 7+).
pub const ENTRIES: usize = 10;
const FRESH: usize = 0;
const SKIPPING: usize = 1;
fn open(words: u8) -> usize {
    2 + words.min(7) as usize
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Exit {
    pub words: u32,
    pub sentences: u32,
    pub short: u32,
    skipping: bool,
    prev_end: bool,
    nonempty: bool,
    piece_words: u8,
}

/// What one line does to the wording counts, for each state it can be entered in.
#[derive(Clone, Debug)]
pub struct LineWording {
    pub bangs: u32,
    pub asks: u32,
    pub exits: [Exit; ENTRIES],
}

/// Run the sentence-split scanner over `text` from the state `entry`. Returns where it ends, and the byte offset just
/// past the first split (the whitespace after a sentence end), if there is one.
fn scan_from(text: &str, entry: usize, stop_at_split: bool) -> (Exit, Option<usize>) {
    let mut e = Exit {
        skipping: entry == SKIPPING,
        nonempty: entry >= 2,
        piece_words: if entry >= 2 { (entry - 2) as u8 } else { 0 },
        ..Default::default()
    };
    let mut in_word = false;
    for (i, c) in text.char_indices() {
        if space_fast(c) {
            if e.skipping {
                continue;
            }
            if e.prev_end {
                if e.nonempty {
                    e.sentences += 1;
                    e.short += (e.piece_words <= 6) as u32;
                }
                e.nonempty = false;
                e.piece_words = 0;
                e.skipping = true;
                in_word = false;
                e.prev_end = false;
                if stop_at_split {
                    return (e, Some(i + c.len_utf8()));
                }
                continue;
            } else {
                e.nonempty = true;
            }
            in_word = false;
            e.prev_end = false;
            continue;
        }
        e.skipping = false;
        e.nonempty = true;
        if !in_word {
            in_word = true;
            e.words += 1;
            e.piece_words = (e.piece_words + 1).min(7);
        }
        e.prev_end = SENTENCE_END.contains(&c);
    }
    (e, None)
}

fn piece_words_after(entry: usize, words: u32) -> u8 {
    let carried = if entry >= 2 { (entry - 2) as u32 } else { 0 };
    (carried + words).min(7) as u8
}

impl LineWording {
    /// One scan of the line, then the exit for each way of entering it worked out from that scan.
    pub fn new(text: &str) -> Self {
        let mut exits = [Exit::default(); ENTRIES];
        let (fresh, split) = scan_from(text, FRESH, true);
        match split {
            Some(at) => {
                // Every entry reaches the same first break with the piece non-empty (it holds the sentence end), so
                // the break always counts one sentence; only whether that sentence was short depends on the entry.
                let head_words = fresh.words;
                let (rest, _) = scan_from(&text[at..], SKIPPING, false);
                for (entry, slot) in exits.iter_mut().enumerate() {
                    *slot = Exit {
                        words: head_words + rest.words,
                        sentences: 1 + rest.sentences,
                        short: (piece_words_after(entry, head_words) <= 6) as u32 + rest.short,
                        ..rest
                    };
                }
            }
            None => {
                let solid = text.chars().any(|c| !space_fast(c));
                for (entry, slot) in exits.iter_mut().enumerate() {
                    *slot = Exit {
                        words: fresh.words,
                        sentences: 0,
                        short: 0,
                        skipping: entry == SKIPPING && !solid,
                        prev_end: fresh.prev_end,
                        nonempty: match entry {
                            FRESH => !text.is_empty(),
                            SKIPPING => solid,
                            _ => true,
                        },
                        piece_words: piece_words_after(entry, fresh.words),
                    };
                }
            }
        }
        LineWording {
            bangs: text.chars().filter(|&c| c == '!').count() as u32,
            asks: text.chars().filter(|&c| c == '?').count() as u32,
            exits,
        }
    }

    /// The same, by scanning the line once for each entry. Kept to test `new` against.
    pub fn by_full_scans(text: &str) -> Self {
        let mut exits = [Exit::default(); ENTRIES];
        for (entry, slot) in exits.iter_mut().enumerate() {
            *slot = scan_from(text, entry, false).0;
        }
        LineWording {
            bangs: text.chars().filter(|&c| c == '!').count() as u32,
            asks: text.chars().filter(|&c| c == '?').count() as u32,
            exits,
        }
    }
}

/// wording_stats of `" ".join(lines)`, from each line's LineWording.
pub fn joined_wording<'a>(lines: impl Iterator<Item = &'a LineWording>) -> WordingStats {
    let mut st = WordingStats {
        words: 0,
        bangs: 0,
        asks: 0,
        sentences: 0,
        short: 0,
    };
    let mut prev: Option<Exit> = None;
    for line in lines {
        let entry = match prev {
            None => FRESH,
            // the joining space
            Some(p) if p.skipping => SKIPPING,
            Some(p) if p.prev_end => {
                if p.nonempty {
                    st.sentences += 1;
                    st.short += (p.piece_words <= 6) as usize;
                }
                SKIPPING
            }
            Some(p) => open(p.piece_words),
        };
        let ex = line.exits[entry];
        st.words += ex.words as usize;
        st.sentences += ex.sentences as usize;
        st.short += ex.short as usize;
        st.bangs += line.bangs as usize;
        st.asks += line.asks as usize;
        prev = Some(ex);
    }
    if let Some(p) = prev {
        if !p.skipping && p.nonempty {
            st.sentences += 1;
            st.short += (p.piece_words <= 6) as usize;
        }
    }
    st
}

/// `^\W*(w1|w2|...)\b` (case-insensitive, optionally `(?!['’])`) over a stream of characters.
pub fn opens_with_chars<I: Iterator<Item = char> + Clone>(
    chars: I,
    words: &[&str],
    no_apostrophe_after: bool,
) -> bool {
    let mut rest = chars.skip_while(|&c| !is_word(c)).peekable();
    if rest.peek().is_none() {
        return false;
    }
    words.iter().any(|w| {
        let mut it = rest.clone();
        for wc in w.chars() {
            match it.next() {
                Some(c) if fold(c) == wc => {}
                _ => return false,
            }
        }
        match it.next() {
            None => true,
            Some(n) => !is_word(n) && !(no_apostrophe_after && (n == '\'' || n == '’')),
        }
    })
}

pub fn continues_chars<I: Iterator<Item = char> + Clone>(chars: I) -> bool {
    opens_with_chars(chars, &CONTINUES, true)
}
pub fn question_chars<I: Iterator<Item = char> + Clone>(chars: I) -> bool {
    opens_with_chars(chars, &QUESTION, false)
}
pub fn punchy_chars<I: Iterator<Item = char> + Clone>(chars: I) -> bool {
    opens_with_chars(chars, &PUNCHY_OPENER, false)
}

/// The first sentence of `text.strip()` (clip_hook.first_sentence): how many characters it runs from the first
/// non-space character, how many words it has, and whether it ends in ? or ! once trailing space is dropped.
pub fn first_sentence_info<I: Iterator<Item = char> + Clone>(chars: I) -> (usize, usize, bool) {
    let mut it = chars.skip_while(|&c| is_space(c)).peekable();
    let (mut n, mut words, mut in_word) = (0usize, 0usize, false);
    let (mut last_solid, mut solid_len) = (None, 0usize);
    while let Some(c) = it.next() {
        n += 1;
        if is_space(c) {
            in_word = false;
            continue;
        }
        if !in_word {
            in_word = true;
            words += 1;
        }
        last_solid = Some(c);
        solid_len = n;
        if SENTENCE_END.contains(&c) && it.peek().is_none_or(|&p| is_space(p)) {
            return (n, words, c == '?' || c == '!');
        }
    }
    (
        solid_len,
        words,
        matches!(last_solid, Some('?') | Some('!')),
    )
}

/// The characters of `text.strip()` from its start (leading spaces dropped).
pub fn stripped<I: Iterator<Item = char> + Clone>(chars: I) -> impl Iterator<Item = char> + Clone {
    chars.skip_while(|&c| is_space(c))
}

/// first_sentence_info, but only when the first sentence ends inside these characters (a sentence end followed by a
/// space or by the end). None when the text is blank or never finishes a sentence, since then the next line decides.
pub fn first_sentence_within<I: Iterator<Item = char> + Clone>(
    chars: I,
) -> Option<(usize, usize, bool)> {
    let mut it = chars.skip_while(|&c| is_space(c)).peekable();
    let (mut n, mut words, mut in_word) = (0usize, 0usize, false);
    while let Some(c) = it.next() {
        n += 1;
        if is_space(c) {
            in_word = false;
            continue;
        }
        if !in_word {
            in_word = true;
            words += 1;
        }
        if SENTENCE_END.contains(&c) && it.peek().is_none_or(|&p| is_space(p)) {
            return Some((n, words, c == '?' || c == '!'));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts() -> Vec<String> {
        let atoms = [
            "a", "and", "Why", "no", "don't", ".", "!", "?", "…", "\"", ")", " ", "  ", "\n", "\t",
            "é", "ſo", "x.", "y?!",
        ];
        let mut out = vec![String::new()];
        let mut seed = 12345u64;
        for _ in 0..20000 {
            let mut s = String::new();
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let n = (seed >> 59) as usize;
            for _ in 0..n {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                s.push_str(atoms[(seed >> 33) as usize % atoms.len()]);
            }
            out.push(s);
        }
        out
    }

    #[test]
    fn one_scan_matches_a_scan_per_entry() {
        for t in texts() {
            let fast = LineWording::new(&t);
            let slow = LineWording::by_full_scans(&t);
            for e in 0..ENTRIES {
                assert_eq!(fast.exits[e], slow.exits[e], "text {:?} entry {}", t, e);
            }
        }
    }

    #[test]
    fn joined_lines_read_like_the_joined_text() {
        let ts = texts();
        for w in ts.windows(3) {
            let joined = format!("{} {} {}", w[0], w[1], w[2]);
            let direct = wording_stats(&joined);
            let lines: Vec<LineWording> = w.iter().map(|t| LineWording::new(t)).collect();
            let via = joined_wording(lines.iter());
            assert_eq!(
                (
                    direct.words,
                    direct.bangs,
                    direct.asks,
                    direct.sentences,
                    direct.short
                ),
                (via.words, via.bangs, via.asks, via.sentences, via.short),
                "{:?}",
                joined
            );
        }
    }
}
