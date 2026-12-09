# Audio output

Settings has an Audio block with seven rows. The values live under the `audio` setting in `config.db` and are applied to the player when they change and at the start of every play.

## Where the list comes from

`tv_core::audio::outputs::ProcOutputs` reads only `/proc/asound`: `cards` for the card id and driver, `card*/pcm*p/info` for the playback devices, and `card*/eld#*` for HDMI sinks. `aplay -L` is not on the image and is not used.

Each output has a stable id built from the card id and device number (`vc4hdmi1:0`, `Device:0`), never the card number, which changes with USB order. The friendly name is HDMI 1, HDMI 2 (in card order), Headphones, USB audio, or the card's own name. The kind is hdmi, analog, usb or bluetooth. An HDMI output carries whether a sink is connected (`monitor_present`) and the parsed ELD.

The ELD parser is `tv_core::audio::eld`. It reads both the `/proc` text and the raw CEA-861 bytes: monitor name, speaker allocation, short audio descriptors (format, channels, sample rates) and the sink's audio sync delay. Passthrough work reads the same struct.

## Settings

| Key | Values | Default and why |
|---|---|---|
| `output` | `auto` or an output id | `auto`: a connected HDMI sink, else the first non HDMI output, else the first output. A choice |
| `channels` | `auto`, `2.0`, `5.1`, `7.1` | `auto`: the ELD speaker allocation capped by the sink's PCM channel limit, 2.0 when there is no ELD. From the device |
| `volume` | 0 to 100 | 100, so the box adds no attenuation of its own. A choice. Applied as a software gain on the sink, 5 percent steps |
| `mute` | on or off | off |
| `delay_ms` | -500 to 500, 50 ms steps | 0. The player offers no latency report, so the bound is a stated choice. Positive plays the sound later. Applied live through `ts-offset` on the sink |
| `passthrough` | on or off | off. Stored, ignored and shown greyed with the reason until bitstream output exists |

Night mode is left out: neither lumina nor the GStreamer build in the image offers dynamic range compression cheaply.

An `audio.toml` that does not parse is not imported, is copied to `audio.toml.bak`, and the defaults are used with a notice. Out of range numbers are clamped.

## Applying

The sink is the `tvbenchaudiosink` bin (`audio_sink.rs`). What it wraps depends on the host. On Linux with a sound server (PipeWire or PulseAudio, found by the `pipewire-0` or `pulse/native` socket in `XDG_RUNTIME_DIR`), on macOS and on Windows the default is `System default`: the bin tries `pipewiresink`, `pulsesink`, then `autoaudiosink` with no device, so the server routes, mixes and follows the user's default device and volume. A named server sink sets `target-object` or `device`. A stored `hw:` id such as `USB:0` in `audio.toml` is ignored there unless the user picked it in this session, and the start up notice says so. The kiosk image runs no sound server, so `auto` and any stored id keep opening `alsasink device=hw:CARD=<id>,DEV=<n>` with the ELD, channel and passthrough logic. `TVBENCH_AUDIO_SERVER=none|pipewire|pulse` overrides the detection. Channels set the sink channel limit, which feeds `audio_policy::SinkCaps`, so track ranking and the downmix caps follow the setting. Volume, mute and delay change a running pipeline. Output and channel changes take effect on the next play. `TVBENCH_FAKE_AUDIO` swaps the inner sink for `fakesink`. When the chosen output cannot be opened the bin falls back to `fakesink` so the video keeps playing, and keeps the open error text, which Test sound shows. Test sound plays one second of a 440 Hz tone through the same choice.

Every two seconds the list is read again. When the chosen output is not connected or has gone, the box uses the automatic output and shows a message once, and keeps the saved choice. When the device returns it is used again.

The channel count and bitstream list for the badge note under the audio badge are read from `AudioControl` in `Env` and copied to `Stage` once per frame, so a change on the main thread shows in the same frame. There is no global for it.

The phone remote volume and mute commands go through the same settings, so they change the saved `volume` and `mute` and show in the Settings rows on the next frame.

## Not tested on the Pi 5

The `/proc/asound` layouts are modelled on the vc4 HDMI cards but no Pi 5 has been read. The ALSA device names, the live delay on `alsasink`, 5.1 and 7.1 over HDMI and unplug handling are untested on hardware. See `status.md` for the on box steps.
