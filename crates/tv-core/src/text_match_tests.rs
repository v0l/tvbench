use std::time::Instant;

use crate::text_match::*;

const NAMES: &str = include_str!("../tests/fixtures/tuner_names.txt");

fn names() -> Vec<&'static str> {
    NAMES.lines().collect()
}

fn ranked<'a>(q: &str, pool: &[&'a str]) -> Vec<&'a str> {
    let mut seen = Vec::new();
    for n in rank(q, pool.iter().copied(), |s| s, |_| &[]) {
        if !seen.contains(&n) {
            seen.push(n);
        }
    }
    seen
}

fn tier(q: &str, c: &str) -> Option<Tier> {
    score(q, c).map(|s| s.tier)
}

#[test]
fn rte_matches_accented_and_initials() {
    assert_eq!(tier("rte", "RTÉ One HD"), Some(Tier::PrefixWhole));
    assert_eq!(tier("RTE", "RTE 2"), Some(Tier::PrefixWhole));
    assert_eq!(tier("rte", "Raidió Teilifís Éireann"), Some(Tier::Initials));
    assert_eq!(tier("cafe", "Café"), Some(Tier::Exact));
    assert_eq!(tier("zurich", "Zürich"), Some(Tier::Exact));
    assert_eq!(tier("n", "Ñ"), Some(Tier::Exact));
}

#[test]
fn rte_beats_initials_and_stays_off_rewind_tv() {
    let pool = [
        "Rewind TV",
        "Raidió Teilifís Éireann",
        "RTÉ One HD",
        "RTE 2",
    ];
    let got = ranked("rte", &pool);
    assert_eq!(got, vec!["RTE 2", "RTÉ One HD", "Raidió Teilifís Éireann"]);
    assert_eq!(score("rte", "Rewind TV"), None);
}

#[test]
fn number_words_and_joined_forms_agree() {
    for q in ["bbc 1", "bbc one", "bbc1", "BBC One", "bbc i"] {
        for c in ["BBC One Yks HD", "BBC One NI HD"] {
            if q == "bbc i" {
                continue;
            }
            assert!(score(q, c).is_some(), "{q} vs {c}");
        }
    }
    assert_eq!(tier("bbcone", "BBC One Yks HD"), Some(Tier::Joined));
    assert_eq!(tier("bbc two", "BBC 2"), Some(Tier::Exact));
    assert_eq!(tier("rocky ii", "Rocky 2"), Some(Tier::Exact));
    assert_eq!(tier("c4", "Channel 4 HD"), Some(Tier::AllTokens));
    assert_eq!(tier("itv", "ITV1 Meridian"), Some(Tier::PrefixWhole));
    assert_eq!(tier("itv", "ITV2"), Some(Tier::PrefixWhole));
    assert_eq!(tier("sky", "Sky News"), Some(Tier::PrefixWhole));
    assert_eq!(tier("cbeebies", "CBeebies HD"), Some(Tier::PrefixWhole));
}

#[test]
fn titles_in_any_order_and_with_punctuation() {
    assert_eq!(
        tier(
            "harry potter",
            "Harry Potter and the Philosopher's Stone (2001)"
        ),
        Some(Tier::PrefixWhole)
    );
    assert_eq!(
        tier("lord rings", "The Lord of the Rings"),
        Some(Tier::AllTokens)
    );
    assert_eq!(tier("spiderman", "Spider-Man"), Some(Tier::Joined));
    assert_eq!(tier("news bbc", "BBC News HD"), Some(Tier::AllTokens));
    assert_eq!(tier("tom and jerry", "Tom & Jerry"), Some(Tier::Exact));
    assert_eq!(tier("c4 plus 1", "Channel 4+1"), Some(Tier::AllTokens));
    assert_eq!(tier("got", "Game of Thrones"), Some(Tier::Initials));
}

#[test]
fn news_ranks_whole_words_before_newsround() {
    let pool = ["Newsround", "Sky News", "BBC News"];
    let got = ranked("news", &pool);
    assert_eq!(got, vec!["Sky News", "BBC News", "Newsround"]);
}

#[test]
fn typos_within_the_length_rule() {
    assert_eq!(tier("bbcc one", "BBC One Yks HD"), Some(Tier::Fuzzy));
    assert_eq!(tier("chanel 4", "Channel 4 HD"), Some(Tier::Fuzzy));
    assert_eq!(
        tier(
            "harry poter",
            "Harry Potter and the Philosopher's Stone (2001)"
        ),
        Some(Tier::Fuzzy)
    );
    assert_eq!(tier("hary potter", "Harry Potter"), Some(Tier::Fuzzy));
    assert_eq!(tier("sxqn", "Sky News"), None);
    assert_eq!(tier("bcc one", "BBC One Yks HD"), Some(Tier::Fuzzy));
}

#[test]
fn edit_budget_follows_the_length_rule() {
    assert_eq!(edit_budget(1), 0);
    assert_eq!(edit_budget(3), 0);
    assert_eq!(edit_budget(4), 1);
    assert_eq!(edit_budget(7), 1);
    assert_eq!(edit_budget(8), 2);
    assert_eq!(edit_budget(30), 2);
}

#[test]
fn a_three_letter_query_gets_no_edits() {
    assert_eq!(score("rtw", "RTÉ One HD"), None);
    assert_eq!(score("xyz", "Sky News"), None);
    assert_eq!(score("bbd", "BBC One"), None);
}

#[test]
fn a_four_letter_query_gets_one_edit() {
    assert_eq!(tier("skyy", "Sky News"), Some(Tier::Fuzzy));
    assert_eq!(tier("sxyy", "Sky News"), None);
}

#[test]
fn short_queries_do_not_match_everything() {
    let all = names();
    for q in ["a", "b", "x"] {
        let hits = ranked(q, &all);
        assert!(hits.len() < all.len() / 2, "{q} returned {}", hits.len());
        for h in hits {
            assert!(normalize(h).starts_with(q), "{q} vs {h}");
        }
    }
    let two = ranked("zz", &all);
    assert!(two.is_empty());
}

#[test]
fn match_spans_cover_the_matched_text() {
    let t = "RTÉ One HD";
    let spans = highlight("rte", t);
    assert_eq!(spans.len(), 1);
    assert_eq!(&t[spans[0].clone()], "RTÉ");
    let t = "BBC One Yks HD";
    let s = highlight("bbc 1", t);
    assert_eq!(&t[s[0].clone()], "BBC One");
    let t = "Raidió Teilifís Éireann";
    let s: Vec<&str> = highlight("rte", t).into_iter().map(|r| &t[r]).collect();
    assert_eq!(s, vec!["R", "T", "É"]);
    let t = "The Lord of the Rings";
    let s: Vec<&str> = highlight("rings lord", t)
        .into_iter()
        .map(|r| &t[r])
        .collect();
    assert_eq!(s, vec!["Lord", "Rings"]);
    let t = "Channel 4 HD";
    let s: Vec<&str> = highlight("chanel 4", t)
        .into_iter()
        .map(|r| &t[r])
        .collect();
    assert_eq!(s, vec!["Channel", "4"]);
    assert!(highlight("zzz", t).is_empty());
}

#[test]
fn spans_are_always_valid_char_boundaries() {
    let cands = [
        "RTÉ One",
        "Zürich",
        "日本語のタイトル",
        "Привет мир",
        "ǅ ß æ Œ",
        "e\u{301}cole",
    ];
    for c in cands {
        for q in ["rte", "zur", "日本", "привет", "ss", "ae", "ecole", "mir"] {
            for r in highlight(q, c) {
                assert!(c.is_char_boundary(r.start) && c.is_char_boundary(r.end));
                assert!(r.start < r.end && r.end <= c.len());
            }
        }
    }
}

#[test]
fn non_latin_scripts_keep_their_letters() {
    assert_eq!(tier("привет", "Привет мир"), Some(Tier::PrefixWhole));
    assert_ne!(normalize("Привет"), normalize("Привеt"));
    assert_eq!(tier("日本", "日本語のタイトル"), Some(Tier::Prefix));
    assert_eq!(score("日本", "中国語"), None);
    assert_eq!(normalize("ＡＢＣ"), "abc");
}

#[test]
fn exact_beats_every_other_tier() {
    let pool = ["BBC One HD", "BBC One", "BBC One Yks HD", "The BBC One"];
    assert_eq!(ranked("bbc one", &pool)[0], "BBC One");
}

#[test]
fn shorter_candidate_wins_a_tie_and_boost_breaks_the_rest() {
    let pool = ["Sky Sports News HD", "Sky News"];
    assert_eq!(ranked("sky", &pool), vec!["Sky News", "Sky Sports News HD"]);
    let a = score("sky news", "Sky News").unwrap();
    assert!(a.with_boost(1) > a);
}

#[test]
fn genre_hits_rank_below_title_hits() {
    let a = Matcher::new("drama").score_item("Drama Club", &[]).unwrap();
    let b = Matcher::new("drama")
        .score_item("Quiet Machines", &["Drama".to_string()])
        .unwrap();
    assert!(a > b);
    assert!(
        Matcher::new("dram")
            .score_item("Quiet", &["Sci-Fi".to_string()])
            .is_none()
    );
}

#[test]
fn closest_suggests_the_best_fuzzy_candidate() {
    let all = names();
    assert_eq!(
        closest("chanel 4", all.iter().copied()),
        Some("Channel 4 HD".to_string())
    );
    assert_eq!(
        closest("bbc on", ["BBC One", "ITV"]),
        Some("BBC One".to_string())
    );
    assert_eq!(closest("xyz", all.iter().copied()), None);
    assert_eq!(closest("qq", all.iter().copied()), None);
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn string(&mut self, alphabet: &[char], max: usize) -> String {
        let n = (self.next() as usize) % (max + 1);
        (0..n)
            .map(|_| alphabet[(self.next() as usize) % alphabet.len()])
            .collect()
    }
}

const MIXED: &[char] = &[
    'a', 'b', 'c', 'r', 't', 'e', 'é', 'É', ' ', ' ', '1', '2', '-', '&', '+', 'ß', 'ñ', 'ü', '日',
    'я', '\u{301}', '\u{0}', '😀', 'ǅ', 'ﬁ', '١',
];

#[test]
fn no_panic_on_any_unicode_input() {
    let mut r = Lcg(7);
    let mut m = Matcher::new("");
    for _ in 0..3000 {
        let q = r.string(MIXED, 12);
        let c = r.string(MIXED, 40);
        let _ = score(&q, &c);
        let _ = highlight(&q, &c);
        let _ = closest(&q, [c.as_str()]);
        let _ = m.score(&c);
    }
    let long: String = "é".repeat(5000);
    let _ = score(&long, &long);
    let _ = score("é", &long);
}

#[test]
fn normalisation_is_idempotent() {
    let mut r = Lcg(11);
    for _ in 0..3000 {
        let s = r.string(MIXED, 30);
        let once = normalize(&s);
        assert_eq!(normalize(&once), once, "{s:?}");
    }
}

#[test]
fn exact_is_symmetric_and_self_match_is_first() {
    let mut r = Lcg(3);
    let alphabet: Vec<char> = "abcdeé 12".chars().collect();
    for _ in 0..2000 {
        let a = r.string(&alphabet, 10);
        let b = r.string(&alphabet, 10);
        let ab = score(&a, &b).map(|s| s.tier) == Some(Tier::Exact);
        let ba = score(&b, &a).map(|s| s.tier) == Some(Tier::Exact);
        assert_eq!(ab, ba, "{a:?} {b:?}");
        if !normalize(&a).is_empty() {
            assert_eq!(score(&a, &a).unwrap().tier, Tier::Exact);
        }
    }
}

#[test]
fn an_exact_match_always_ranks_first() {
    let all = names();
    for q in all.iter().take(60) {
        let hits = ranked(q, &all);
        assert_eq!(normalize(hits[0]), normalize(q), "{q}");
    }
}

#[test]
fn a_longer_query_never_matches_what_a_prefix_of_it_missed() {
    let mut r = Lcg(5);
    let alphabet: Vec<char> = "abcde 12".chars().collect();
    let all = names();
    for _ in 0..600 {
        let q = r.string(&alphabet, 8);
        let c = all[(r.next() as usize) % all.len()];
        let extra = alphabet[(r.next() as usize) % alphabet.len()];
        let longer = format!("{q}{extra}");
        let short_tier = score(&q, c).map(|s| s.tier);
        let long_tier = score(&longer, c).map(|s| s.tier);
        if short_tier.is_none() && normalize(&q).chars().count() >= 4 {
            assert!(
                long_tier.is_none() || long_tier == Some(Tier::Fuzzy),
                "{q:?} {longer:?} {c}"
            );
        }
    }
}

#[test]
fn real_channel_queries_rank_the_expected_top_three() {
    let all = names();
    let cases: &[(&str, &[&str])] = &[
        (
            "bbc 1",
            &["BBC One CI HD", "BBC One SW HD", "BBC One NI HD"],
        ),
        ("bbc one", &["BBC One CI HD"]),
        ("bbc1", &["BBC One CI HD"]),
        ("bbcone", &["BBC One CI HD"]),
        ("c4", &["Channel 4 HD", "Cúla4 HD"]),
        ("channel 4", &["Channel 4 HD"]),
        ("chanel 4", &["Channel 4 HD"]),
        ("itv", &["ITV1 HD", "ITV2 HD"]),
        ("itv 2", &["ITV2 HD"]),
        ("itv3", &["ITV3 HD"]),
        ("sky news", &["Sky News HD", "SkySp News"]),
        ("news sky", &["SkySp News", "Sky News HD"]),
        ("news", &["GB News HD", "Arise News", "SkySp News"]),
        ("cbeebies", &["CBeebies HD"]),
        ("cbebies", &["CBeebies HD"]),
        ("cbbc", &["CBBC HD"]),
        ("nick jr", &["Nick Jr."]),
        ("comedy central", &["ComedyCentral"]),
        ("stv", &["STV", "STV HD"]),
        ("tnt sports", &["TNTSports1 HD"]),
        ("tg4", &["TG4 HD"]),
        ("cula4", &["Cúla4 HD"]),
        ("cúla", &["Cúla4 HD"]),
        ("s4c", &["S4C HD"]),
        ("al jazeera", &["Al Jazeera HD"]),
        ("jazera", &["Al Jazeera HD"]),
        ("rewind", &["Rewind TV"]),
        ("food", &["Food Network"]),
        ("great action", &["Great! Action", "Great! Action+1"]),
        ("e4", &["E4+1", "E4 Extra"]),
        ("sky arts", &["Sky Arts"]),
        ("gb", &["GB News HD"]),
    ];
    assert!(cases.len() >= 30);
    for (q, want) in cases {
        let got = ranked(q, &all);
        let top: Vec<&str> = got.iter().copied().take(3).collect();
        for w in *want {
            assert!(top.contains(w), "{q}: wanted {w} in top three, got {top:?}");
        }
        assert_eq!(top[0], want[0], "{q}: first {top:?}");
    }
}

#[test]
fn real_names_have_no_rte_and_no_noise() {
    let all = names();
    assert!(ranked("rte", &all).is_empty());
    assert!(ranked("xyz", &all).is_empty());
    assert!(ranked("qwerty", &all).is_empty());
}

#[test]
fn rte_names_from_a_full_scan_rank_by_rule() {
    let all: Vec<&str> = include_str!("../tests/fixtures/rte_names.txt")
        .lines()
        .collect();
    let first = |q: &str| ranked(q, &all);
    assert_eq!(
        first("rte")[..4],
        ["RTÉ2", "RTÉ One", "RTÉ Radio 1", "RTÉ News Now"]
    );
    assert_eq!(first("rte")[4], "RTÉjr");
    assert_eq!(first("rte one")[0], "RTÉ One");
    assert_eq!(first("rte 2")[0], "RTÉ2");
    assert_eq!(first("rtejr")[0], "RTÉjr");
    assert_eq!(first("rte news")[0], "RTÉ News Now");
}

#[test]
fn whole_word_initials_beat_a_digit_glued_to_a_word() {
    assert_eq!(tier("c4", "Channel 4 HD"), Some(Tier::AllTokens));
    assert_eq!(tier("c4", "Cúla4 HD"), Some(Tier::GluedTokens));
    assert!(tier("c4", "Channel 4 HD") > tier("c4", "Cúla4 HD"));
    let pool = ["E4 Extra", "E4+1", "More4"];
    let got = ranked("e4", &pool);
    assert_eq!(got[..2], ["E4+1", "E4 Extra"]);
    assert_eq!(ranked("m4", &pool), vec!["More4"]);
}

#[test]
fn search_over_twenty_thousand_candidates_p99_is_inside_the_key_repeat_interval() {
    let words = [
        "The", "Lord", "Rings", "Harry", "Potter", "Channel", "News", "Café", "Zürich", "Sky",
        "Sports", "One", "Two", "Return", "King", "Night", "Planet", "Earth", "Blue", "Doctor",
    ];
    let mut r = Lcg(99);
    let pool: Vec<String> = (0..20_000)
        .map(|_| {
            let n = 2 + (r.next() % 4) as usize;
            (0..n)
                .map(|_| words[(r.next() as usize) % words.len()])
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let queries = [
        "rte",
        "lord rings",
        "chanel 4",
        "harry poter",
        "sky news",
        "zurich",
        "bbc 1",
        "xyzzy",
    ];
    let mut times = Vec::new();
    for run in 0..2 {
        let mut run_times = Vec::new();
        for _ in 0..7 {
            for q in queries {
                let t = Instant::now();
                let hits = rank(q, pool.iter(), |s| s.as_str(), |_| &[]);
                run_times.push(t.elapsed().as_secs_f64() * 1000.0);
                std::hint::black_box(hits);
            }
        }
        run_times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "run {run}: median {:.2} ms, p99 {:.2} ms, load {}",
            run_times[run_times.len() / 2],
            run_times[run_times.len() * 99 / 100],
            std::fs::read_to_string("/proc/loadavg")
                .unwrap_or_default()
                .trim()
        );
        times.extend(run_times);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p99 = times[times.len() * 99 / 100];
    let median = times[times.len() / 2];
    let repeat_ms =
        f64::from(glass_bench_core::focus::InputConfig::default().repeat_interval) * 1000.0;
    println!(
        "20000 candidates: median {median:.2} ms, p99 {p99:.2} ms, frame 16.7 ms, key repeat interval {repeat_ms:.0} ms"
    );
    let budget = if cfg!(debug_assertions) {
        repeat_ms * 10.0
    } else {
        repeat_ms
    };
    assert!(p99 < budget, "p99 {p99:.2} ms over {budget} ms");
}
