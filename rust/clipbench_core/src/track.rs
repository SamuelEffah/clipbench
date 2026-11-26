//! A loudness or motion track (one integer a step) with the range sums, maxima and counts scoring asks for,
//! answered without walking the whole range each time.

use std::sync::OnceLock;

const BLOCK: usize = 16; // for maxima
const COUNT_BLOCK: usize = 64; // for counts

pub struct Track {
    pub v: Vec<i64>,
    prefix: Vec<i64>,
    /// Max of each whole block, then a sparse table over those maxima.
    block_max: Vec<Vec<i64>>,
    /// Counts of values >= t before each block boundary, for values in 0..=255. Built on first use.
    counts: OnceLock<Option<Vec<u32>>>,
}

/// Python slice bounds `v[lo:hi]` for a list of length n.
pub fn slice_bounds(lo: i64, hi: i64, n: usize) -> (usize, usize) {
    let n = n as i64;
    let fix = |i: i64| -> i64 {
        if i < 0 {
            (i + n).max(0)
        } else {
            i.min(n)
        }
    };
    let (a, b) = (fix(lo), fix(hi));
    if b <= a {
        (a as usize, a as usize)
    } else {
        (a as usize, b as usize)
    }
}

impl Track {
    pub fn new(v: Vec<i64>) -> Self {
        let mut prefix = Vec::with_capacity(v.len() + 1);
        let mut s = 0i64;
        prefix.push(0);
        for &x in &v {
            s += x;
            prefix.push(s);
        }
        let nb = v.len() / BLOCK;
        let mut level0 = Vec::with_capacity(nb);
        for b in 0..nb {
            level0.push(*v[b * BLOCK..(b + 1) * BLOCK].iter().max().unwrap());
        }
        let mut block_max = vec![level0];
        let mut width = 1;
        while width * 2 <= nb {
            let prev = block_max.last().unwrap();
            let next: Vec<i64> = (0..=nb - width * 2)
                .map(|i| prev[i].max(prev[i + width]))
                .collect();
            block_max.push(next);
            width *= 2;
        }
        Track {
            v,
            prefix,
            block_max,
            counts: OnceLock::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.v.len()
    }

    /// Sum of v[a..b] (exact).
    pub fn sum(&self, a: usize, b: usize) -> i64 {
        self.prefix[b] - self.prefix[a]
    }

    /// Max of v[a..b], b > a.
    pub fn max(&self, a: usize, b: usize) -> i64 {
        let sb = a.div_ceil(BLOCK);
        let eb = b / BLOCK;
        if sb >= eb {
            return *self.v[a..b].iter().max().unwrap();
        }
        let mut m = i64::MIN;
        for &x in &self.v[a..sb * BLOCK] {
            m = m.max(x);
        }
        for &x in &self.v[eb * BLOCK..b] {
            m = m.max(x);
        }
        let span = eb - sb;
        let k = (usize::BITS - 1 - span.leading_zeros()) as usize;
        let row = &self.block_max[k];
        m.max(row[sb]).max(row[eb - (1 << k)])
    }

    fn count_table(&self) -> Option<&Vec<u32>> {
        self.counts
            .get_or_init(|| {
                if self.v.iter().any(|&x| !(0..=255).contains(&x)) {
                    return None;
                }
                let nb = self.v.len() / COUNT_BLOCK;
                // table[b * 257 + t] = how many of v[0 .. b*BLOCK] are >= t
                let mut table = vec![0u32; (nb + 1) * 257];
                let mut hist = [0u32; 256];
                for b in 0..nb {
                    for &x in &self.v[b * COUNT_BLOCK..(b + 1) * COUNT_BLOCK] {
                        hist[x as usize] += 1;
                    }
                    let row = &mut table[(b + 1) * 257..(b + 2) * 257];
                    let mut run = 0u32;
                    for t in (0..256).rev() {
                        run += hist[t];
                        row[t] = run;
                    }
                }
                Some(table)
            })
            .as_ref()
    }

    /// How many of v[a..b] are >= t (t an integer threshold).
    pub fn count_at_least(&self, a: usize, b: usize, t: i64) -> usize {
        let brute = |lo: usize, hi: usize| self.v[lo..hi].iter().filter(|&&x| x >= t).count();
        if t <= 0 && self.count_table().is_some() {
            return b - a;
        }
        let sb = a.div_ceil(COUNT_BLOCK);
        let eb = b / COUNT_BLOCK;
        match self.count_table() {
            Some(table) if sb < eb && t <= 255 => {
                let t = t as usize;
                let whole = (table[eb * 257 + t] - table[sb * 257 + t]) as usize;
                whole + brute(a, sb * COUNT_BLOCK) + brute(eb * COUNT_BLOCK, b)
            }
            Some(_) if t > 255 => 0,
            _ => brute(a, b),
        }
    }
}
