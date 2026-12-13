# Time to sync after a resume

`scripts/resume-sync-pair.sh` makes a 20 s 25 fps clip with `scripts/make-resume-fixture.sh`, opens a PipeWire null sink of its own, plays the clip through `playcheck` from 10 s on the ALSA `default` device and prints `synced_ms`, the time from play to a position half a second past the resume point. The same check runs as two tests in `crates/tv-app/tests/lumina_player.rs`: `a_resumed_mkv_on_the_real_sink_path_is_in_sync_within_two_seconds` (real sink path) and `a_resumed_25_fps_mkv_shows_frames_at_the_resume_point_within_two_seconds` (fake sink, the fast case).

The fake sink skips the device buffer and start threshold code, so only the real sink test catches an audio device that never starts.

## Measuring on your own file

Play a movie that resumes mid file, then read the log:

```
grep -E "playback started|decode path|audio output|reject window start|offset rebase" ~/.config/tvbench/logs/tvbench.log
```

The time from the `playback started` line to the last `reject window start` of that play is the time to sync. A healthy start has no `offset rebase` line, at most one `reject window start` report per 5 s (it carries a repeat count), and the `Audio clock` row in the playback info panel shows the clock running with a device buffer of a few hundred ms. A device buffer near 11 s, or `samples_played=0` with `audio not started` lines, is the stall of an ALSA device whose start threshold is the whole buffer.
