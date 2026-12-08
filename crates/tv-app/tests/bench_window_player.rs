use std::path::Path;

fn source(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap()
}

fn body_of<'a>(text: &'a str, signature: &str) -> &'a str {
    let start = text
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} not found"));
    let rest = &text[start..];
    let end = rest[1..]
        .find("\nfn ")
        .or_else(|| rest[1..].find("\npub fn "))
        .map(|i| i + 1)
        .unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn the_window_bench_attaches_the_player_through_the_shared_function() {
    let window = source("src/window.rs");
    let body = body_of(&window, "fn start_bench(");
    assert!(
        body.contains("attach_player_for_scenario("),
        "start_bench must call bench::run::attach_player_for_scenario"
    );
    assert!(
        body.contains("BenchSink::System"),
        "the window path uses the real audio settings"
    );
    assert!(
        !body.contains("use_fake"),
        "the window path never uses the fakesink"
    );
}

#[test]
fn the_headless_bench_attaches_the_player_through_the_shared_function() {
    let run = source("src/bench/run.rs");
    let body = body_of(&run, "pub fn run_headless(");
    assert!(body.contains("attach_player_for_scenario("));
    assert!(body.contains("BenchSink::Fake"));
}

#[test]
fn the_window_normal_run_does_not_attach_a_second_player_over_the_bench_one() {
    let window = source("src/window.rs");
    let at = window
        .find("self.app.use_lumina(")
        .expect("normal run attach");
    let before = &window[..at];
    let guard = before.rsplit('\n').take(3).collect::<Vec<_>>().join("\n");
    assert!(
        guard.contains("self.bench.is_none()"),
        "use_lumina would replace the bench player: {guard}"
    );
}
