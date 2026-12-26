use std::time::{Duration, Instant};

use lumina_video_core::player::CorePlayer;

fn main() {
    let url = std::env::args().nth(1).unwrap();
    lumina_video_core::audio_output::set_null_output(true);
    let mut core = CorePlayer::new(url);
    core.init_decoder();
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(8) {
        if !core.is_initialized() {
            core.check_init_complete();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    for a in core.media_info().audio_tracks {
        println!(
            "{} id={:?} lang={:?} title={:?}",
            a.index, a.id, a.language, a.title
        );
    }
}
