use std::ops::Range;

use unicode_normalization::UnicodeNormalization;

const MAX_CHARS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    Fuzzy,
    Substring,
    Initials,
    Joined,
    GluedTokens,
    AllTokens,
    WordPrefix,
    Prefix,
    WordWhole,
    PrefixWhole,
    Exact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Score {
    pub primary: bool,
    pub tier: Tier,
    pub coverage: u8,
    pub boost: u8,
}

impl Score {
    pub fn with_boost(mut self, boost: u8) -> Score {
        self.boost = boost;
        self
    }
}

pub fn edit_budget(chars: usize) -> usize {
    match chars {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

#[derive(Default)]
struct Norm {
    chars: Vec<char>,
    from: Vec<u32>,
    to: Vec<u32>,
    toks: Vec<(u32, u32)>,
    glued: Vec<bool>,
    bag: u64,
}

#[derive(Default)]
struct Build {
    open: bool,
    digit: bool,
    start: usize,
    latin: bool,
    glue: bool,
    cur: bool,
}

fn bag_bit(c: char) -> u64 {
    1u64 << ((c as u32).wrapping_mul(0x9E37_79B1) >> 26)
}

fn is_mark(c: char) -> bool {
    matches!(c as u32,
        0x300..=0x36F | 0x483..=0x489 | 0x591..=0x5C7 | 0x610..=0x61A | 0x64B..=0x65F
        | 0x900..=0x903 | 0x93A..=0x94F | 0x3099..=0x309A)
}

impl Norm {
    fn clear(&mut self) {
        self.chars.clear();
        self.from.clear();
        self.to.clear();
        self.toks.clear();
        self.glued.clear();
        self.bag = 0;
    }

    fn push(&mut self, c: char, a: usize, b: usize) {
        self.bag |= bag_bit(c);
        self.chars.push(c);
        self.from.push(a as u32);
        self.to.push(b as u32);
    }

    fn close(&mut self, st: &mut Build) {
        if st.open {
            self.toks.push((st.start as u32, self.chars.len() as u32));
            self.glued.push(st.cur);
            st.open = false;
        }
    }

    fn word(&mut self, w: &str, a: usize, b: usize, st: &mut Build) {
        self.close(st);
        st.glue = false;
        st.cur = false;
        st.start = self.chars.len();
        st.open = true;
        st.digit = false;
        for c in w.chars() {
            self.push(c, a, b);
        }
        self.close(st);
        st.latin = true;
    }

    fn letter(&mut self, c: char, a: usize, b: usize, st: &mut Build) {
        let digit = c.is_ascii_digit();
        if st.open && st.digit != digit {
            self.close(st);
            st.glue = true;
        }
        if !st.open {
            st.open = true;
            st.start = self.chars.len();
            st.cur = st.glue;
            st.glue = false;
        }
        st.digit = digit;
        st.latin = c.is_ascii_alphabetic();
        self.push(c, a, b);
    }

    fn lower(&mut self, c: char, a: usize, b: usize, st: &mut Build) {
        match c {
            '\'' | '\u{2019}' | '\u{2bc}' | '`' => {}
            '\u{f8}' => self.letter('o', a, b, st),
            '\u{142}' => self.letter('l', a, b, st),
            '\u{111}' => self.letter('d', a, b, st),
            '\u{131}' => self.letter('i', a, b, st),
            '\u{df}' => {
                self.letter('s', a, b, st);
                self.letter('s', a, b, st);
            }
            '\u{e6}' => {
                self.letter('a', a, b, st);
                self.letter('e', a, b, st);
            }
            '\u{153}' => {
                self.letter('o', a, b, st);
                self.letter('e', a, b, st);
            }
            '&' => self.word("and", a, b, st),
            '+' => self.word("plus", a, b, st),
            c if c.is_alphanumeric() => self.letter(c, a, b, st),
            c if is_mark(c) && st.open => self.push(c, a, b),
            _ => {
                self.close(st);
                st.glue = false;
            }
        }
    }

    fn fold(&mut self, c: char, a: usize, b: usize, st: &mut Build) {
        if matches!(c as u32, 0x300..=0x36F) && st.latin {
            return;
        }
        if c.is_ascii() {
            self.lower(c.to_ascii_lowercase(), a, b, st);
        } else {
            for l in c.to_lowercase() {
                self.lower(l, a, b, st);
            }
        }
    }

    fn build(&mut self, s: &str) {
        self.clear();
        let mut st = Build::default();
        for (i, ch) in s.char_indices() {
            if self.chars.len() >= MAX_CHARS {
                break;
            }
            let end = i + ch.len_utf8();
            if ch.is_ascii() {
                self.fold(ch, i, end, &mut st);
            } else {
                for d in std::iter::once(ch).nfkd() {
                    self.fold(d, i, end, &mut st);
                }
            }
        }
        self.close(&mut st);
    }

    fn tok(&self, i: usize) -> &[char] {
        let (a, b) = self.toks[i];
        &self.chars[a as usize..b as usize]
    }

    fn span(&self, a: usize, b: usize) -> (u32, u32) {
        (self.from[a], self.to[b - 1])
    }

    fn numberize(&self, out: &mut Norm) {
        out.clear();
        for i in 0..self.toks.len() {
            let (a, b) = (self.toks[i].0 as usize, self.toks[i].1 as usize);
            let start = out.chars.len() as u32;
            match number_word(&self.chars[a..b]) {
                Some(v) => {
                    let (f, t) = self.span(a, b);
                    for d in v.to_string().chars() {
                        out.chars.push(d);
                        out.from.push(f);
                        out.to.push(t);
                    }
                }
                None => {
                    for k in a..b {
                        out.chars.push(self.chars[k]);
                        out.from.push(self.from[k]);
                        out.to.push(self.to[k]);
                    }
                }
            }
            out.toks.push((start, out.chars.len() as u32));
            out.glued.push(self.glued[i]);
        }
        out.bag = out.chars.iter().fold(0, |b, c| b | bag_bit(*c));
    }

    fn has_number(&self) -> bool {
        (0..self.toks.len()).any(|i| {
            let t = self.tok(i);
            t.iter().all(|c| c.is_ascii_digit()) || number_word(t).is_some()
        })
    }
}

const WORDS: [(&str, u32); 36] = [
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("thirteen", 13),
    ("fourteen", 14),
    ("fifteen", 15),
    ("sixteen", 16),
    ("seventeen", 17),
    ("eighteen", 18),
    ("nineteen", 19),
    ("twenty", 20),
    ("ii", 2),
    ("iii", 3),
    ("iv", 4),
    ("vi", 6),
    ("vii", 7),
    ("viii", 8),
    ("ix", 9),
    ("xi", 11),
    ("xii", 12),
    ("xiii", 13),
    ("xiv", 14),
    ("xv", 15),
    ("xvi", 16),
    ("xvii", 17),
    ("xviii", 18),
    ("xix", 19),
];

fn number_word(t: &[char]) -> Option<u32> {
    if t.len() > 9 || t.len() < 2 {
        return None;
    }
    if t.len() == 2 && t.iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let found = WORDS
        .iter()
        .find(|(w, _)| w.len() == t.len() && w.chars().zip(t).all(|(a, b)| a == *b));
    match found {
        Some((_, v)) => Some(*v),
        None if t.len() == 2 && t[0] == 'x' && t[1] == 'x' => Some(20),
        None => None,
    }
}

fn dl(a: &[char], b: &[char], max: usize, buf: &mut Vec<u16>) -> usize {
    let (n, m) = (a.len(), b.len());
    if n.abs_diff(m) > max {
        return max + 1;
    }
    let w = m + 1;
    buf.clear();
    buf.resize((n + 1) * w, 0);
    for i in 0..=n {
        buf[i * w] = i as u16;
    }
    for (j, cell) in buf.iter_mut().enumerate().take(m + 1) {
        *cell = j as u16;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = u16::from(a[i - 1] != b[j - 1]);
            let mut v = (buf[(i - 1) * w + j] + 1)
                .min(buf[i * w + j - 1] + 1)
                .min(buf[(i - 1) * w + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(buf[(i - 2) * w + j - 2] + 1);
            }
            buf[i * w + j] = v;
        }
    }
    buf[n * w + m] as usize
}

pub fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    dl(&a, &b, usize::MAX / 2, &mut Vec::new())
}

type Spans = Vec<(u32, u32)>;

fn assign(
    q: &Norm,
    c: &Norm,
    budget: usize,
    buf: &mut Vec<u16>,
    spans: &mut Spans,
    used_out: &mut u128,
) -> Option<usize> {
    let (n, m) = (q.toks.len(), c.toks.len());
    if n > m {
        return None;
    }
    let mut used: u128 = 0;
    let mut done: u128 = 0;
    spans.clear();
    for qi in 0..n {
        let qt = q.tok(qi);
        if let Some(ci) = (0..m).find(|&ci| used >> ci & 1 == 0 && c.tok(ci) == qt) {
            used |= 1 << ci;
            done |= 1 << qi;
            let (a, b) = c.toks[ci];
            spans.push(c.span(a as usize, b as usize));
        }
    }
    for qi in 0..n {
        if done >> qi & 1 == 1 {
            continue;
        }
        let qt = q.tok(qi);
        if let Some(ci) = (0..m).find(|&ci| used >> ci & 1 == 0 && c.tok(ci).starts_with(qt)) {
            used |= 1 << ci;
            done |= 1 << qi;
            let a = c.toks[ci].0 as usize;
            spans.push(c.span(a, a + qt.len()));
        }
    }
    let mut cost = 0;
    *used_out = used;
    for qi in 0..n {
        if done >> qi & 1 == 1 {
            continue;
        }
        let qt = q.tok(qi);
        let cap = edit_budget(qt.len()).min(budget.saturating_sub(cost));
        if cap == 0 {
            return None;
        }
        let mut best: Option<(usize, usize)> = None;
        for ci in 0..m {
            if used >> ci & 1 == 1 {
                continue;
            }
            let ct = c.tok(ci);
            let whole = dl(qt, ct, cap, buf);
            let head = &ct[..ct.len().min(qt.len())];
            let part = dl(qt, head, cap, buf);
            let d = whole.min(part);
            if d <= cap && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, ci));
            }
        }
        let (d, ci) = best?;
        used |= 1 << ci;
        *used_out = used;
        cost += d;
        let (a, b) = c.toks[ci];
        spans.push(c.span(a as usize, b as usize));
    }
    Some(cost)
}

fn windows(q: &Norm, c: &Norm, spans: &mut Spans) -> Option<Tier> {
    let (n, m) = (q.toks.len(), c.toks.len());
    if n > m {
        return None;
    }
    let mut best: Option<(Tier, usize)> = None;
    for start in 0..=m - n {
        if (0..n - 1).any(|i| c.tok(start + i) != q.tok(i)) {
            continue;
        }
        let lq = q.tok(n - 1);
        let lc = c.tok(start + n - 1);
        let whole = lq == lc;
        if !whole && !lc.starts_with(lq) {
            continue;
        }
        let tier = match (start == 0, whole, n == m) {
            (true, true, true) => Tier::Exact,
            (true, true, false) => Tier::PrefixWhole,
            (false, true, _) => Tier::WordWhole,
            (true, false, _) => Tier::Prefix,
            (false, false, _) => Tier::WordPrefix,
        };
        if best.is_none_or(|(t, _)| tier > t) {
            best = Some((tier, start));
        }
    }
    let (tier, start) = best?;
    spans.clear();
    let a = c.toks[start].0 as usize;
    let lq = q.tok(n - 1).len();
    let last = c.toks[start + n - 1].0 as usize;
    let end = if tier == Tier::Prefix || tier == Tier::WordPrefix {
        last + lq
    } else {
        c.toks[start + n - 1].1 as usize
    };
    spans.push(c.span(a, end));
    Some(tier)
}

fn same_digits(a: &[char], b: &[char]) -> bool {
    a.iter()
        .filter(|c| c.is_ascii_digit())
        .eq(b.iter().filter(|c| c.is_ascii_digit()))
}

struct Scratch {
    buf: Vec<u16>,
}

fn eval(
    q: &Norm,
    c: &Norm,
    budget: usize,
    floor: Tier,
    sc: &mut Scratch,
    spans: &mut Spans,
) -> Option<Tier> {
    if q.toks.is_empty() || c.toks.is_empty() {
        return None;
    }
    if (q.bag & !c.bag).count_ones() as usize > budget {
        return None;
    }
    let ql = q.chars.len();
    if let Some(t) = windows(q, c, spans) {
        return (t >= floor).then_some(t);
    }
    let mut used = 0u128;
    let ordered = assign(q, c, 0, &mut sc.buf, spans, &mut used) == Some(0);
    if floor <= Tier::GluedTokens && ordered {
        let glued = (0..c.toks.len().min(128)).any(|i| used >> i & 1 == 1 && c.glued[i]);
        return Some(if glued {
            Tier::GluedTokens
        } else {
            Tier::AllTokens
        });
    }
    if floor > Tier::Initials || ql < 3 {
        return None;
    }
    if floor <= Tier::Joined {
        for &(s, _) in &c.toks {
            let s = s as usize;
            if c.chars[s..].starts_with(&q.chars) {
                spans.clear();
                spans.push(c.span(s, s + ql));
                return Some(Tier::Joined);
            }
        }
    }
    if floor <= Tier::Initials && ql <= c.toks.len() {
        let hit = (0..ql).all(|i| c.chars[c.toks[i].0 as usize] == q.chars[i]);
        if hit {
            spans.clear();
            for i in 0..ql {
                let s = c.toks[i].0 as usize;
                spans.push(c.span(s, s + 1));
            }
            return Some(Tier::Initials);
        }
    }
    if c.chars.len() >= ql
        && let Some(p) = c.chars.windows(ql).position(|w| w == q.chars.as_slice())
    {
        spans.clear();
        spans.push(c.span(p, p + ql));
        return Some(Tier::Substring);
    }
    if budget > 0 {
        if assign(q, c, budget, &mut sc.buf, spans, &mut used).is_some() {
            return Some(Tier::Fuzzy);
        }
        for len in [ql, ql + 1, ql.saturating_sub(1)] {
            let len = len.min(c.chars.len());
            if len > 0
                && same_digits(&q.chars, &c.chars[..len])
                && dl(&q.chars, &c.chars[..len], budget, &mut sc.buf) <= budget
            {
                spans.clear();
                spans.push(c.span(0, len));
                return Some(Tier::Fuzzy);
            }
        }
    }
    None
}

fn ascii_bag_reject(qbag: u64, candidate: &str, budget: usize) -> bool {
    let mut bag = 0u64;
    for b in candidate.bytes() {
        if b >= 0x80 || b == b'&' || b == b'+' {
            return false;
        }
        bag |= bag_bit(b.to_ascii_lowercase() as char);
    }
    (qbag & !bag).count_ones() as usize > budget
}

pub struct Matcher {
    q: Norm,
    qn: Norm,
    use_num: bool,
    c: Norm,
    cn: Norm,
    sc: Scratch,
    best: Spans,
    tmp: Spans,
}

impl Matcher {
    pub fn new(query: &str) -> Matcher {
        let mut q = Norm::default();
        q.build(query);
        let mut qn = Norm::default();
        let use_num = q.has_number();
        if use_num {
            q.numberize(&mut qn);
        }
        Matcher {
            q,
            qn,
            use_num,
            c: Norm::default(),
            cn: Norm::default(),
            sc: Scratch { buf: Vec::new() },
            best: Vec::new(),
            tmp: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.q.chars.is_empty()
    }

    fn floor(&self) -> Tier {
        match self.q.chars.len() {
            0 | 1 => Tier::Prefix,
            2 => Tier::GluedTokens,
            _ => Tier::Fuzzy,
        }
    }

    pub fn score(&mut self, candidate: &str) -> Option<Score> {
        if self.q.chars.is_empty() {
            return None;
        }
        let budget = edit_budget(self.q.chars.len());
        if !self.use_num && ascii_bag_reject(self.q.bag, candidate, budget) {
            return None;
        }
        self.c.build(candidate);
        if self.c.chars.is_empty() {
            return None;
        }
        let floor = self.floor();
        let mut best: Option<(Tier, u8)> = None;
        let cov = |ql: usize, cl: usize| (ql * 99 / cl.max(1)).min(99) as u8;
        let tokcov = |q: &Norm, c: &Norm| (q.toks.len() * 99 / c.toks.len().max(1)).min(99) as u8;
        if let Some(t) = eval(
            &self.q,
            &self.c,
            budget,
            floor,
            &mut self.sc,
            &mut self.best,
        ) {
            let k = if matches!(t, Tier::AllTokens | Tier::GluedTokens) {
                tokcov(&self.q, &self.c)
            } else {
                cov(self.q.chars.len(), self.c.chars.len())
            };
            best = Some((t, k));
        }
        if self.use_num {
            self.c.numberize(&mut self.cn);
            if let Some(t) = eval(
                &self.qn,
                &self.cn,
                budget,
                floor,
                &mut self.sc,
                &mut self.tmp,
            ) {
                let c = if matches!(t, Tier::AllTokens | Tier::GluedTokens) {
                    tokcov(&self.qn, &self.cn)
                } else {
                    cov(self.qn.chars.len(), self.cn.chars.len())
                };
                if best.is_none_or(|b| (t, c) > b) {
                    best = Some((t, c));
                    std::mem::swap(&mut self.best, &mut self.tmp);
                }
            }
        }
        let (tier, coverage) = best?;
        Some(Score {
            primary: true,
            tier,
            coverage,
            boost: 0,
        })
    }

    pub fn spans(&self) -> Vec<Range<usize>> {
        let mut v: Vec<(u32, u32)> = self.best.clone();
        v.sort_unstable();
        let mut out: Vec<Range<usize>> = Vec::new();
        for (a, b) in v {
            let (a, b) = (a as usize, b as usize);
            match out.last_mut() {
                Some(last) if a <= last.end => last.end = last.end.max(b),
                _ => out.push(a..b),
            }
        }
        out
    }

    pub fn score_item(&mut self, title: &str, genres: &[String]) -> Option<Score> {
        if let Some(s) = self.score(title) {
            return Some(s);
        }
        let mut best: Option<Score> = None;
        for g in genres {
            if let Some(s) = self.score(g)
                && s.tier >= Tier::WordPrefix
            {
                let s = Score {
                    primary: false,
                    ..s
                };
                if best.is_none_or(|b| s > b) {
                    best = Some(s);
                }
            }
        }
        best
    }
}

pub fn score(query: &str, candidate: &str) -> Option<Score> {
    Matcher::new(query).score(candidate)
}

pub fn highlight(query: &str, candidate: &str) -> Vec<Range<usize>> {
    let mut m = Matcher::new(query);
    match m.score(candidate) {
        Some(_) => m.spans(),
        None => Vec::new(),
    }
}

pub fn normalize(s: &str) -> String {
    let mut n = Norm::default();
    n.build(s);
    let mut out = String::new();
    for i in 0..n.toks.len() {
        if i > 0 {
            out.push(' ');
        }
        out.extend(n.tok(i));
    }
    out
}

pub fn rank<T>(
    query: &str,
    items: impl IntoIterator<Item = T>,
    title: impl Fn(&T) -> &str,
    genres: impl Fn(&T) -> &[String],
) -> Vec<T> {
    let mut m = Matcher::new(query);
    let mut scored: Vec<(Score, usize, T)> = Vec::new();
    for it in items {
        if let Some(s) = m.score_item(title(&it), genres(&it)) {
            let len = title(&it).chars().count();
            scored.push((s, len, it));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, t)| t).collect()
}

pub fn closest<S: AsRef<str>>(
    query: &str,
    candidates: impl IntoIterator<Item = S>,
) -> Option<String> {
    let mut q = Norm::default();
    q.build(query);
    let ql = q.chars.len();
    if ql < 3 {
        return None;
    }
    let allowed = edit_budget(ql) + 1;
    let mut c = Norm::default();
    let mut buf = Vec::new();
    let mut best: Option<(usize, usize, String)> = None;
    for cand in candidates {
        let cand = cand.as_ref();
        c.build(cand);
        if c.chars.is_empty() {
            continue;
        }
        let mut d = dl(&q.chars, &c.chars, allowed, &mut buf);
        for len in [ql, ql + 1, ql.saturating_sub(1)] {
            let len = len.min(c.chars.len());
            d = d.min(dl(&q.chars, &c.chars[..len], allowed, &mut buf));
        }
        for i in 0..c.toks.len() {
            d = d.min(dl(&q.chars, c.tok(i), allowed, &mut buf));
        }
        if d <= allowed && d < ql {
            let len = c.chars.len();
            if best
                .as_ref()
                .is_none_or(|(bd, bl, _)| (d, len) < (*bd, *bl))
            {
                best = Some((d, len, cand.to_string()));
            }
        }
    }
    best.map(|(_, _, s)| s)
}
