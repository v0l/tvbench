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
| `channels` | `auto`, `2.0`, `5.1`, `7.1` | `auto`: the ELD speaker allocation capped by the sink's PCM channel limit, 2.0 when there is no ELD. From the device. Stored and used for track ranking and the badge note; the output plays stereo today, see Applying |
| `volume` | 0 to 100 | 100, so the box adds no attenuation of its own. A choice. Applied as a software gain on the samples, 5 percent steps |
| `mute` | on or off | off |
| `delay_ms` | -500 to 500, 50 ms steps | 0. The player offers no latency report, so the bound is a stated choice. Positive plays the sound later. Applied live by moving the audio clock the video follows |
| `passthrough` | on or off | off. Stored, ignored and shown greyed with the reason until bitstream output exists |

Night mode is left out: the FFmpeg audio decoder in lumina has no dynamic range compression.

An `audio.toml` that does not parse is not imported, is copied to `audio.toml.bak`, and the defaults are used with a notice. Out of range numbers are clamped.

## Applying

Audio is decoded by lumina's FFmpeg audio decoder (`MediaAudioDecoder`, resampled to 48 kHz stereo float) on the `tvbench-audio` thread (`audio_pipe.rs`) and written to an ALSA PCM (`audio_out.rs`), float or 16 bit, opened as stereo. The choice of device is `audio_sink::choice_for`:

| Settings target | ALSA device opened |
|---|---|
| System default (a sound server runs, or `auto` on a desktop) | `default`, which on a PipeWire or PulseAudio desktop is the server's ALSA plugin, so the server routes, mixes and follows the user's default device and volume |
| A named server sink | `pipewire:NODE=<name>` through the PipeWire ALSA plugin |
| An output id on the kiosk image | `plughw:CARD=<id>,DEV=<n>`; a stored `hw:` id is opened through `plughw` so ALSA converts rate and format |

A device that will not open is tried once more as `default`, and when that fails too the audio plays to a null output at real time so the video keeps its clock; the open error is kept and Test sound shows it. `TVBENCH_FAKE_AUDIO` (or `audio_sink::use_fake` in tests) uses the null output. Test sound plays one second of a 440 Hz tone through the same choice.

The audio thread drives lumina's `AudioHandle`: the base PTS of the first sample after a start, seek or track change, plus the frames the device has played (`snd_pcm_delay` subtracted). The video scheduler follows that clock. Volume and mute scale the samples, the delay shifts the clock base live, and a track change reopens the decoder at the current position. Output changes take effect on the next play.

Only stereo PCM leaves the box today: lumina's FFmpeg audio decoder outputs mono or stereo and refuses more channels, so a 5.1 or 7.1 track is downmixed by FFmpeg and the Speakers setting cannot raise it. Passthrough has no path. `TVBENCH_AUDIO_SERVER=none|pipewire|pulse` still overrides the sound server detection that picks System default.

Every two seconds the list is read again. When the chosen output is not connected or has gone, the box uses the automatic output and shows a message once, and keeps the saved choice. When the device returns it is used again.

The channel count and bitstream list for the badge note under the audio badge are read from `AudioControl` in `Env` and copied to `Stage` once per frame, so a change on the main thread shows in the same frame. There is no global for it.

The phone remote volume and mute commands go through the same settings, so they change the saved `volume` and `mute` and show in the Settings rows on the next frame.

## webOS

On the LG C4 the TV presents only Opus, so the app decodes every audio track with lumina's FFmpeg decoder (AAC, AC3, EAC3, MP2, MP3, Opus and the rest of that build) and plays 48 kHz stereo PCM through lumina's audio output, cpal's PulseAudio host on the TV's system socket, with cpal's ALSA host as the fallback. This path ignores the Speakers and output device settings, and 5.1 is folded down to stereo. DTS and TrueHD have no decoder in the TV build and are refused by name. Details and the clock rules are in [webos-play.md](webos-play.md). Sound on the TV is not confirmed until the user hears it.

## Not tested on the Pi 5

The `/proc/asound` layouts are modelled on the vc4 HDMI cards but no Pi 5 has been read. The ALSA device names, the live delay, HDMI output through `plughw` and unplug handling are untested on hardware. See `status.md` for the on box steps.
