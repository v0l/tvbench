use tv_core::colour::{ColourInfo, VideoRange};
use tv_core::dovi::DoviPath;
use tv_core::hdr::{HdrDecision, SdrReason};
use tv_core::playback::{PlayMethod, PlayReport, StreamInfo, reason_words};

use lumina_video_core::player_api::{PipelineReading, Track};

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub action: Option<RowAction>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    ShowSdr,
    ShowHdr,
}

impl RowAction {
    pub fn label(self) -> &'static str {
        match self {
            RowAction::ShowSdr => "Show as SDR",
            RowAction::ShowHdr => "Show as HDR",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackInfo {
    pub left: Vec<Section>,
    pub right: Vec<Section>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HdrView {
    pub setting_auto: bool,
    pub decision: Option<HdrDecision>,
    pub link: Option<String>,
    pub kind: tv_core::hdr::DisplayKind,
    pub display: Option<String>,
    pub surface_reason: Option<String>,
    pub output_ramp: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubtitleView {
    pub label: String,
    pub codec: Option<String>,
    pub external: bool,
}

pub struct Inputs<'a> {
    pub stream: Option<&'a StreamInfo>,
    pub report: Option<&'a PlayReport>,
    pub colour: Option<ColourInfo>,
    pub reading: &'a PipelineReading,
    pub audio: Option<&'a Track>,
    pub audio_pick: Option<String>,
    pub subtitle: Option<SubtitleView>,
    pub hdr: HdrView,
    pub source_url: Option<&'a str>,
    pub signal: Option<tv_core::media::SignalReading>,
    pub zap_ms: Option<u32>,
    pub zap_stages: Vec<lumina_video_core::metrics::zap_stages::StageRow>,
    pub live: bool,
    pub audio_only: bool,
    pub outlook: Option<String>,
    pub decoder_note: Option<String>,
    pub attempts: Option<lumina_video_core::decode_attempts::AttemptsView>,
    pub container: Option<String>,
    pub bitstream_refusal: Option<String>,
}

const UNKNOWN: &str = "unknown";

pub fn refusal_line(refusal: Option<&str>) -> Option<String> {
    refusal.map(|why| {
        format!(
            "Surround passthrough refused: {}",
            crate::playback_options::sentence(why)
        )
    })
}

fn row(label: &str, value: impl Into<String>) -> Row {
    Row {
        label: label.to_string(),
        value: value.into(),
        action: None,
    }
}

fn or_unknown(v: Option<String>) -> String {
    v.unwrap_or_else(|| UNKNOWN.to_string())
}

fn query_param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    let query = url.split_once('?')?.1;
    query.split('&').find_map(|kv| {
        kv.split_once('=')
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| v)
    })
}

pub fn live_label(url: Option<&str>) -> String {
    let system = url.and_then(|u| query_param(u, "msys"));
    match system {
        Some(s) if s.starts_with("dvbs") => "Live, satellite".into(),
        Some(s) if s.starts_with("dvbt") => "Live, terrestrial".into(),
        Some(s) if s.starts_with("dvbc") => "Live, cable".into(),
        _ if url.is_some_and(|u| {
            query_param(u, "freq").is_some() && query_param(u, "sr").is_some()
        }) =>
        {
            "Live, satellite".into()
        }
        _ => "Live".into(),
    }
}

pub fn transponder_text(url: &str) -> Option<String> {
    let freq = query_param(url, "freq")?;
    let mut out = format!("{freq} MHz");
    if let Some(p) = query_param(url, "pol") {
        out.push(' ');
        out.push_str(&p.to_uppercase());
    }
    if let Some(sr) = query_param(url, "sr") {
        out.push_str(&format!(", {sr} ks/s"));
    }
    Some(out)
}

pub fn signal_row_text(r: &tv_core::media::SignalReading) -> String {
    format!(
        "{} percent, quality {}, {}",
        r.strength,
        r.quality,
        if r.locked { "locked" } else { "no lock" }
    )
}

pub fn scan_text(
    interlace: lumina_video_core::stream_scan::Interlace,
    deinterlaced: bool,
) -> String {
    if !interlace.is_interlaced() {
        return interlace.words().to_string();
    }
    if deinterlaced {
        format!("{}, deinterlaced", interlace.words())
    } else {
        format!("{}, not deinterlaced", interlace.words())
    }
}

use lumina_video_core::media_names::{audio_codec_name, channel_layout, video_codec_name};

pub fn mbps(bits: u64) -> String {
    format!("{:.1} Mbps", bits as f64 / 1_000_000.0)
}

pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, r)| r)?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_string())
}

pub fn source_label(url: Option<&str>) -> String {
    match url {
        None => UNKNOWN.into(),
        Some(u) if u.starts_with("file://") || u.starts_with('/') => "local file".into(),
        Some(u) => host_of(u).unwrap_or_else(|| UNKNOWN.into()),
    }
}

fn resolution(w: Option<u32>, h: Option<u32>, fps: Option<f32>) -> String {
    let size = match (w, h) {
        (Some(w), Some(h)) => format!("{w}x{h}"),
        _ => return UNKNOWN.into(),
    };
    match fps {
        Some(f) if f > 0.0 => format!("{size} at {} fps", trim_fps(f)),
        _ => size,
    }
}

fn trim_fps(f: f32) -> String {
    let s = format!("{f:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn play_mode(i: &Inputs) -> Section {
    let method = i
        .report
        .and_then(|r| r.method)
        .or(i.stream.map(|s| s.method));
    let mode = match method {
        Some(PlayMethod::DirectPlay) => "Direct play".to_string(),
        Some(PlayMethod::DirectStream) => "Direct stream".to_string(),
        Some(PlayMethod::Transcode) => "Transcode".to_string(),
        None if i.live => live_label(i.source_url),
        None => UNKNOWN.to_string(),
    };
    let mut rows = vec![row("Play mode", mode)];
    if let Some(o) = &i.outlook {
        rows.push(row("Outlook", o.clone()));
    }
    if method == Some(PlayMethod::DirectStream) {
        rows.push(row("", "container remuxed, streams copied"));
    }
    if method == Some(PlayMethod::Transcode)
        && let Some(r) = i.report
    {
        if let Some(v) = r.video_direct {
            rows.push(row("Video", if v { "copied" } else { "re-encoded" }));
        }
        if let Some(a) = r.audio_direct {
            rows.push(row("Audio", if a { "copied" } else { "re-encoded" }));
        }
    }
    let mut reasons: Vec<String> = i
        .report
        .map(|r| r.reasons.iter().map(|c| reason_words(c)).collect())
        .unwrap_or_default();
    if reasons.is_empty()
        && method != Some(PlayMethod::DirectPlay)
        && let Some(r) = i.stream.and_then(|s| s.reason.clone())
    {
        reasons.push(r);
    }
    if !reasons.is_empty() {
        rows.push(row("Why", ""));
    }
    for r in reasons {
        rows.push(row("", r));
    }
    let container = i
        .stream
        .and_then(|s| s.container.clone())
        .or_else(|| i.report.and_then(|r| r.container.clone()))
        .or_else(|| i.container.clone())
        .or_else(|| i.reading.facts.as_ref().and_then(|f| f.container.clone()))
        .map(|c| lumina_video_core::stream_scan::container_name(&c));
    rows.push(row("Container", or_unknown(container)));
    Section {
        title: "Playback",
        rows,
    }
}

fn video(i: &Inputs) -> Section {
    if i.audio_only {
        return Section {
            title: "Video",
            rows: vec![row("Codec", "none, audio only")],
        };
    }
    let s = i.stream;
    let facts = i.reading.facts.as_ref();
    let codec = s
        .and_then(|s| s.video_codec.as_deref())
        .or_else(|| facts.and_then(|f| f.video_codec.as_deref()))
        .map(video_codec_name);
    let profile = s
        .and_then(|s| s.video_profile.clone())
        .or_else(|| facts.and_then(|f| f.profile.clone()));
    let level = s
        .and_then(|s| s.video_level)
        .or_else(|| facts.and_then(|f| f.level));
    let name = codec.map(|c| {
        let mut out = c;
        if let Some(p) = profile {
            out.push(' ');
            out.push_str(&p);
        }
        if let Some(l) = level {
            out.push_str(&format!(" level {}", trim_fps(l)));
        }
        out
    });
    let mut rows = vec![row("Codec", or_unknown(name))];
    rows.push(row(
        "Source",
        resolution(
            s.and_then(|s| s.width)
                .or_else(|| facts.and_then(|f| f.width)),
            s.and_then(|s| s.height)
                .or_else(|| facts.and_then(|f| f.height)),
            s.and_then(|s| s.frame_rate)
                .or_else(|| facts.and_then(|f| f.frame_rate)),
        ),
    ));
    if let Some(interlace) = i.reading.scan {
        rows.push(row(
            "Scan",
            scan_text(interlace, i.reading.deinterlaced.is_some()),
        ));
    }
    if let Some((w, h)) = i.reading.decoded_size {
        rows.push(row("Decoded", format!("{w}x{h}")));
    }
    let rate = s
        .and_then(|s| s.bitrate)
        .or(i.report.and_then(|r| r.bitrate))
        .or_else(|| facts.and_then(|f| f.bitrate));
    rows.push(row(
        "Bitrate",
        rate.map(mbps).unwrap_or_else(|| UNKNOWN.into()),
    ));
    if let Some(p) = &i.reading.presented {
        rows.push(row("Decoder", p.decoder_text()));
        rows.push(row(
            "Picture",
            "Deinterlacing and scaling are left to the TV, app subtitles are off",
        ));
        return Section {
            title: "Video",
            rows,
        };
    }
    let decoder = i.reading.decoder.as_ref().map(|d| {
        format!(
            "{}, {}",
            d.element,
            if d.hardware { "hardware" } else { "software" }
        )
    });
    let decoder = i
        .attempts
        .as_ref()
        .and_then(|a| a.winner.clone())
        .or(decoder);
    rows.push(row("Decoder", or_unknown(decoder)));
    if let Some(a) = &i.attempts {
        rows.extend(a.rows.iter().map(|r| row(&r.label, r.value.clone())));
        if let Some(v) = &a.verdict {
            rows.push(row("Decoder result", v.clone()));
        }
    } else if let Some(why) = i.reading.decoder.as_ref().and_then(|d| d.reason.as_ref()) {
        rows.push(row("Why software", why.clone()));
    }
    if let Some(note) = &i.decoder_note {
        rows.push(row("Decoder note", note.clone()));
    }
    if let (Some(d), Some(l)) = (i.reading.dropped_frames, i.reading.late_frames) {
        rows.push(row("Frames", format!("{d} dropped, {l} late")));
    }
    if let Some(d) = i.reading.deinterlaced {
        rows.push(row(
            "Deinterlacer",
            match d.cost_ms {
                Some(ms) => format!("{}, {:.1} ms per field", d.method, ms),
                None => d.method.to_string(),
            },
        ));
    }
    if let Some(f) = i.reading.fps.filter(|f| *f > 0.0) {
        rows.push(row(
            "Playing at",
            lumina_video_core::deinterlace::policy::playing_text(
                f,
                i.reading.deinterlaced.map(|d| d.frame_fps),
            ),
        ));
    }
    Section {
        title: "Video",
        rows,
    }
}

pub fn range_text(c: &ColourInfo) -> String {
    if let Some(d) = c.dovi {
        let base = format!("Dolby Vision profile {}", d.label());
        return match d.path() {
            Some(DoviPath::BaseHdr10) => format!("{base}, HDR10 base layer"),
            Some(DoviPath::BaseHlg) => format!("{base}, HLG base layer"),
            Some(DoviPath::MapWithRpu) => base,
            None => format!("{base}, compatibility unknown"),
        };
    }
    match c.range {
        VideoRange::Sdr => "SDR".into(),
        VideoRange::Hdr10 => "HDR10".into(),
        VideoRange::Hdr10Plus => "HDR10 plus".into(),
        VideoRange::Hlg => "HLG".into(),
        VideoRange::DolbyVisionSdr => "Dolby Vision, SDR base layer".into(),
        VideoRange::DolbyVision => "Dolby Vision".into(),
        VideoRange::DolbyVisionHdr10 => "Dolby Vision, HDR10 base layer".into(),
        VideoRange::DolbyVisionHlg => "Dolby Vision, HLG base layer".into(),
    }
}

fn sdr_reason(
    r: SdrReason,
    kind: tv_core::hdr::DisplayKind,
    surface_reason: Option<&str>,
) -> Option<String> {
    let noun = kind.noun();
    match r {
        SdrReason::SettingOff => Some("you chose SDR for this run, or TVBENCH_HDR=off".into()),
        SdrReason::ContentIsSdr => None,
        SdrReason::ContentRangeUnknown => Some("the video range is not known".into()),
        SdrReason::DisplayNotRead => Some(format!("the {noun} was not read on this platform")),
        SdrReason::DisplayHasNoPq => Some(format!("the {noun} did not report HDR10 support")),
        SdrReason::SurfaceHasNoPq => Some(match surface_reason {
            Some(why)
                if why.contains(lumina_video_core::playback_plan::WINDOWED_ON_AN_SDR_OUTPUT) =>
            {
                why.to_string()
            }
            Some(why) => format!("the window cannot ask for HDR: {why}"),
            None => "the window cannot ask for HDR on this system".into(),
        }),
        SdrReason::LinkCannotCarryHdr => Some("the HDMI link cannot carry 10 bit".into()),
        SdrReason::DecoderDropsColour => Some("decoder path drops HDR metadata".into()),
    }
}

fn handling(c: &ColourInfo, decision: Option<HdrDecision>) -> String {
    let hdr_out = decision.is_some_and(|d| d.is_hdr());
    if c.maps_with_rpu() {
        return if hdr_out {
            "mapped by tvbench to HDR10".into()
        } else {
            "mapped by tvbench, tone mapped to SDR".into()
        };
    }
    match (c.output_transfer(), hdr_out) {
        (Some(_), false)
            if decision
                == Some(HdrDecision::Sdr(
                    tv_core::hdr::SdrReason::DecoderDropsColour,
                )) =>
        {
            "HDR data lost before display".into()
        }
        (Some(glasswork_core::Transfer::Sdr), _) => "plays as SDR".into(),
        (Some(glasswork_core::Transfer::Pq), true) => "plays as HDR10".into(),
        (Some(glasswork_core::Transfer::Hlg), true) => "plays as HLG, sent as HDR10".into(),
        (Some(_), false) => "tone mapped to SDR".into(),
        (None, _) => "not known".into(),
    }
}

fn hdr(i: &Inputs) -> Section {
    let mut rows = Vec::new();
    let presented = i.reading.presented.is_some();
    match &i.colour {
        Some(c) => {
            rows.push(row("Range", range_text(c)));
            if c.range.is_hdr() {
                let how = if presented {
                    format!("shown by the TV as {}", range_text(c))
                } else {
                    handling(c, i.hdr.decision)
                };
                rows.push(row("Handled as", how));
            }
        }
        None => rows.push(row("Range", UNKNOWN)),
    }
    if let Some(dv) = i
        .reading
        .presented
        .as_ref()
        .and_then(|p| p.dolby_vision.clone())
    {
        rows.push(row("Dolby Vision", dv));
    }
    if let Some(c) = i.colour.filter(|c| c.range.is_hdr()) {
        if let Some(m) = c.mastering.filter(|m| m.max_nits > 0.0) {
            rows.push(row(
                "Mastering",
                format!(
                    "{} to {} nits",
                    nits_text(m.min_nits),
                    nits_text(m.max_nits)
                ),
            ));
        }
        if let Some(l) = c.light.filter(|l| l.max_content_nits > 0.0) {
            rows.push(row(
                "Content light",
                format!(
                    "MaxCLL {:.0}, MaxFALL {:.0} nits",
                    l.max_content_nits, l.max_frame_average_nits
                ),
            ));
        }
    }
    let monitor = i.hdr.kind == tv_core::hdr::DisplayKind::Monitor;
    if let Some(d) = &i.hdr.display
        && !presented
    {
        rows.push(row("Display", d.clone()));
    }
    let output = match i.hdr.decision {
        _ if presented => "the TV's own picture engine".to_string(),
        Some(HdrDecision::Pq { .. }) if monitor => "HDR10 PQ to the display".to_string(),
        Some(HdrDecision::Pq { .. }) => "HDR10 PQ over HDMI".to_string(),
        Some(HdrDecision::Sdr(_)) => "SDR".to_string(),
        None => UNKNOWN.to_string(),
    };
    let mut output_row = row("Output", output);
    if !presented && matches!(i.hdr.decision, Some(HdrDecision::Pq { .. })) {
        output_row.action = Some(RowAction::ShowSdr);
    }
    rows.push(output_row);
    if !presented
        && matches!(i.hdr.decision, Some(HdrDecision::Pq { .. }))
        && let Some(ramp) = &i.hdr.output_ramp
    {
        rows.push(row("Output ramp", ramp.clone()));
    }
    if let Some(HdrDecision::Sdr(r)) = i.hdr.decision
        && !presented
        && i.colour.is_some_and(|c| c.range.is_hdr())
        && let Some(why) = sdr_reason(r, i.hdr.kind, i.hdr.surface_reason.as_deref())
    {
        let mut why_row = row("Why SDR", why);
        if r == SdrReason::SettingOff {
            why_row.action = Some(RowAction::ShowHdr);
        }
        rows.push(why_row);
    }
    if monitor {
        if let Some(link) = i.hdr.link.clone() {
            rows.push(row("Link", link));
        }
    } else {
        rows.push(row(
            "HDMI link",
            i.hdr.link.clone().unwrap_or_else(|| UNKNOWN.into()),
        ));
    }
    let hdr_involved = matches!(i.hdr.decision, Some(HdrDecision::Pq { .. }));
    if hdr_involved && !presented {
        rows.push(row(
            "Verified",
            "HDR10 is sent to the display, the connector HDR metadata is not read back",
        ));
    }
    Section { title: "HDR", rows }
}

fn nits_text(n: f32) -> String {
    if n >= 10.0 {
        format!("{n:.0}")
    } else {
        let s = format!("{n:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn audio(i: &Inputs) -> Section {
    let mut rows = Vec::new();
    match i.audio {
        Some(t) => {
            let mut codec = t.codec.as_deref().map(audio_codec_name);
            if let Some(c) = codec.as_mut().filter(|_| t.atmos) {
                c.push_str(" Atmos");
            }
            if let (Some(c), Some(ch)) = (codec.as_mut(), t.channels) {
                c.push_str(&format!(", {}", channel_layout(ch)));
            }
            rows.push(row("Track", or_unknown(codec)));
            if let Some(l) = t.lang.clone().or_else(|| t.title.clone()) {
                rows.push(row("Language", l));
            }
            if let Some(hz) = t.sample_rate {
                rows.push(row(
                    "Sample rate",
                    format!("{} kHz", trim_fps(hz as f32 / 1000.0)),
                ));
            }
            if let Some(b) = t.bitrate {
                rows.push(row("Bitrate", format!("{} kb/s", b / 1000)));
            }
        }
        None => rows.push(row("Track", UNKNOWN)),
    }
    let out = i.reading.audio_out.as_ref();
    rows.push(row("Output", or_unknown(out.map(|o| o.display()))));
    if let Some(hz) = out.and_then(|o| o.sample_rate) {
        rows.push(row(
            "Output rate",
            format!("{} kHz", trim_fps(hz as f32 / 1000.0)),
        ));
    }
    rows.push(row(
        "Passthrough",
        match out.map(|o| o.passthrough) {
            Some(true) => "On",
            Some(false) => "Off",
            None => UNKNOWN,
        },
    ));
    if let (Some(t), Some(out)) = (i.audio, out)
        && let Some(ch) = t.channels
        && !out.passthrough
        && ch > out.channels
    {
        rows.push(row(
            "Downmix",
            format!("{} to {}", channel_layout(ch), channel_layout(out.channels)),
        ));
    }
    if let Some(p) = &i.audio_pick {
        rows.push(row("Picked", p.clone()));
    }
    if let Some(why) = refusal_line(i.bitstream_refusal.as_deref()) {
        rows.push(row("Surround passthrough", why));
    }
    if let Some(h) = &i.reading.audio_health {
        for (label, value) in h.rows() {
            rows.push(row(label, value));
        }
    }
    Section {
        title: "Audio",
        rows,
    }
}

fn subtitles(i: &Inputs) -> Section {
    let mut rows = Vec::new();
    match &i.subtitle {
        None => rows.push(row("Track", "off")),
        Some(s) => {
            rows.push(row("Track", s.label.clone()));
            rows.push(row("Format", or_unknown(s.codec.clone())));
            let burned = i.report.is_some_and(|r| {
                r.method == Some(PlayMethod::Transcode)
                    && r.reasons.iter().any(|c| c == "SubtitleCodecNotSupported")
            });
            rows.push(row(
                "Drawn",
                if burned {
                    "burned in by the server"
                } else {
                    "rendered here"
                },
            ));
        }
    }
    Section {
        title: "Subtitles",
        rows,
    }
}

fn network(i: &Inputs) -> Section {
    let mut rows = vec![row("Source", source_label(i.source_url))];
    if i.live {
        rows.push(row(
            "Signal",
            i.signal
                .as_ref()
                .map(signal_row_text)
                .unwrap_or_else(|| "not reported by this tuner".into()),
        ));
        if let Some(t) = i.source_url.and_then(transponder_text) {
            rows.push(row("Transponder", t));
        }
        if let Some(ms) = i.zap_ms {
            rows.push(row("Zap time", format!("{ms} ms")));
        }
        for stage in &i.zap_stages {
            rows.push(row(
                &format!("Zap: {}", stage.name.to_lowercase()),
                format!("{} ms", stage.ms),
            ));
        }
    }
    rows.push(row(
        "Buffer",
        i.reading
            .buffer_percent
            .map(|p| format!("{p} percent full"))
            .unwrap_or_else(|| UNKNOWN.into()),
    ));
    if let Some(b) = i.reading.average_bitrate {
        rows.push(row("Last 10 s", mbps(b)));
    }
    Section {
        title: "Network",
        rows,
    }
}

impl PlaybackInfo {
    pub fn build(i: &Inputs) -> PlaybackInfo {
        PlaybackInfo {
            left: vec![play_mode(i), video(i), network(i)],
            right: vec![hdr(i), audio(i), subtitles(i)],
        }
    }

    pub fn sections(&self) -> impl Iterator<Item = &Section> {
        self.left.iter().chain(self.right.iter())
    }

    pub fn row_count(&self) -> usize {
        self.sections().map(|s| s.rows.len()).sum()
    }

    pub fn find(&self, label: &str) -> Vec<&Row> {
        self.sections()
            .flat_map(|s| s.rows.iter())
            .filter(|r| r.label == label)
            .collect()
    }

    pub fn value_in(&self, section: &str, label: &str) -> Option<&str> {
        self.sections()
            .find(|s| s.title == section)?
            .rows
            .iter()
            .find(|r| r.label == label)
            .map(|r| r.value.as_str())
    }

    pub fn all_text(&self) -> String {
        let mut out = String::new();
        for s in self.sections() {
            out.push_str(s.title);
            out.push('\n');
            for r in &s.rows {
                out.push_str(&r.label);
                out.push(' ');
                out.push_str(&r.value);
                out.push('\n');
            }
        }
        out
    }
}

pub fn audio_pick_reason(tracks: &[Track]) -> Option<String> {
    let chosen = tracks.iter().find(|t| t.selected)?;
    let default = tracks.iter().find(|t| t.default)?;
    if default.id == chosen.id {
        return None;
    }
    let why = default.unavailable.as_deref()?;
    Some(format!("the default track cannot be played, {why}"))
}

pub fn subtitle_view(
    tracks: &[Track],
    external: &[crate::playback::ExternalSub],
    active: Option<i64>,
) -> Option<SubtitleView> {
    let id = active?;
    if let Some(t) = tracks.iter().find(|t| t.id == id) {
        let (label, _) = crate::controls::track_label(t);
        return Some(SubtitleView {
            label,
            codec: t.codec.clone(),
            external: false,
        });
    }
    let e = external.iter().find(|e| e.id == id)?;
    Some(SubtitleView {
        label: e
            .lang
            .clone()
            .or_else(|| e.title.clone())
            .unwrap_or_else(|| "External".into()),
        codec: Some("srt".into()),
        external: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_video_core::player_api::DecoderPick;
    use tv_core::dovi::DoviInfo;
    use tv_core::hdr::HdrLink;

    fn hevc_hdr10() -> StreamInfo {
        StreamInfo {
            container: Some("mkv".into()),
            video_codec: Some("hevc".into()),
            audio_codec: Some("eac3".into()),
            width: Some(3840),
            height: Some(2160),
            bitrate: Some(42_300_000),
            method: PlayMethod::DirectPlay,
            reason: None,
            colour: Some(ColourInfo::new(VideoRange::Hdr10)),
            video_profile: Some("Main 10".into()),
            video_level: Some(5.1),
            frame_rate: Some(23.976),
            bit_depth: Some(10),
        }
    }

    fn eac3_track() -> Track {
        let mut t = Track::new(1, "audio");
        t.codec = Some("eac3".into());
        t.channels = Some(6);
        t.lang = Some("English".into());
        t.sample_rate = Some(48_000);
        t.bitrate = Some(640_000);
        t.selected = true;
        t.default = true;
        t
    }

    fn pcm_out(channels: u32) -> lumina_video_core::player_api::AudioOut {
        lumina_video_core::player_api::AudioOut {
            passthrough: false,
            codec: "Dolby Digital Plus".into(),
            channels,
            atmos: false,
            sample_rate: None,
        }
    }

    fn reading() -> PipelineReading {
        PipelineReading {
            decoder: Some(DecoderPick::named("hwmedia:v4l2", true)),
            decoded_size: Some((3840, 2160)),
            fps: Some(23.97),
            dropped_frames: Some(2),
            late_frames: Some(5),
            buffer_percent: Some(100),
            average_bitrate: Some(38_100_000),
            audio_out: Some(pcm_out(6)),
            ..Default::default()
        }
    }

    fn base<'a>(
        stream: Option<&'a StreamInfo>,
        reading: &'a PipelineReading,
        audio: Option<&'a Track>,
    ) -> Inputs<'a> {
        Inputs {
            stream,
            report: None,
            colour: stream.and_then(|s| s.colour),
            reading,
            audio,
            audio_pick: None,
            subtitle: None,
            hdr: HdrView {
                setting_auto: true,
                decision: Some(HdrDecision::Pq {
                    link: HdrLink::Ycbcr422,
                }),
                link: Some("3840x2160 60 Hz 10 bit YCbCr 4:2:2".into()),
                ..HdrView::default()
            },
            source_url: Some("https://media.example.org:8920/Videos/1/stream?api_key=SECRET123"),
            signal: None,
            zap_ms: None,
            zap_stages: Vec::new(),
            live: false,
            audio_only: false,
            outlook: None,
            decoder_note: None,
            attempts: None,
            container: None,
            bitstream_refusal: None,
        }
    }

    #[test]
    fn a_software_pick_without_planned_attempts_still_shows_why() {
        let s = hevc_hdr10();
        let mut r = reading();
        r.decoder = Some(DecoderPick {
            element: "ffmpeg software".into(),
            hardware: false,
            reason: Some("hwmedia route plays 8 bit video, this stream is 10 bit".into()),
            attempts: Vec::new(),
        });
        let info = PlaybackInfo::build(&base(Some(&s), &r, None));
        assert_eq!(
            info.value_in("Video", "Decoder"),
            Some("ffmpeg software, software")
        );
        assert_eq!(
            info.value_in("Video", "Why software"),
            Some("hwmedia route plays 8 bit video, this stream is 10 bit")
        );
    }

    #[test]
    fn direct_play_hevc_hdr10_with_eac3_reads_every_row() {
        let s = hevc_hdr10();
        let r = reading();
        let t = eac3_track();
        let info = PlaybackInfo::build(&base(Some(&s), &r, Some(&t)));
        assert_eq!(info.value_in("Playback", "Play mode"), Some("Direct play"));
        assert_eq!(info.value_in("Playback", "Why"), None);
        assert_eq!(
            info.value_in("Video", "Codec"),
            Some("HEVC Main 10 level 5.1")
        );
        assert_eq!(
            info.value_in("Video", "Source"),
            Some("3840x2160 at 23.98 fps")
        );
        assert_eq!(info.value_in("Video", "Bitrate"), Some("42.3 Mbps"));
        assert_eq!(
            info.value_in("Video", "Decoder"),
            Some("hwmedia:v4l2, hardware")
        );
        assert_eq!(info.value_in("Video", "Frames"), Some("2 dropped, 5 late"));
        assert_eq!(info.value_in("HDR", "Range"), Some("HDR10"));
        assert_eq!(info.value_in("HDR", "Handled as"), Some("plays as HDR10"));
        assert_eq!(info.value_in("HDR", "Output"), Some("HDR10 PQ over HDMI"));
        assert_eq!(
            info.value_in("HDR", "Verified"),
            Some("HDR10 is sent to the display, the connector HDR metadata is not read back")
        );
        assert_eq!(
            info.value_in("Audio", "Track"),
            Some("Dolby Digital Plus (EAC3), 5.1")
        );
        assert_eq!(info.value_in("Audio", "Sample rate"), Some("48 kHz"));
        assert_eq!(info.value_in("Audio", "Bitrate"), Some("640 kb/s"));
        assert_eq!(info.value_in("Audio", "Output"), Some("PCM 5.1"));
        assert_eq!(info.value_in("Audio", "Passthrough"), Some("Off"));
        assert_eq!(info.value_in("Audio", "Downmix"), None);
        assert_eq!(
            info.value_in("Network", "Source"),
            Some("media.example.org:8920")
        );
        assert_eq!(info.value_in("Network", "Last 10 s"), Some("38.1 Mbps"));
    }

    #[test]
    fn a_transcode_with_two_reasons_lists_both_in_plain_words() {
        let mut s = hevc_hdr10();
        s.method = PlayMethod::Transcode;
        s.colour = None;
        let report = PlayReport {
            method: Some(PlayMethod::Transcode),
            video_direct: Some(false),
            audio_direct: Some(true),
            reasons: vec![
                "AudioCodecNotSupported".into(),
                "ContainerBitrateExceedsLimit".into(),
            ],
            bitrate: Some(8_000_000),
            ..PlayReport::unknown()
        };
        let r = reading();
        let t = eac3_track();
        let mut inputs = base(Some(&s), &r, Some(&t));
        inputs.report = Some(&report);
        inputs.colour = Some(ColourInfo::new(VideoRange::Hdr10));
        inputs.hdr.decision = Some(HdrDecision::Sdr(SdrReason::DisplayHasNoPq));
        let info = PlaybackInfo::build(&inputs);
        assert_eq!(info.value_in("Playback", "Play mode"), Some("Transcode"));
        assert_eq!(info.value_in("Playback", "Video"), Some("re-encoded"));
        assert_eq!(info.value_in("Playback", "Audio"), Some("copied"));
        assert_eq!(info.value_in("Playback", "Why"), Some(""));
        let rows: Vec<&str> = info
            .sections()
            .find(|s| s.title == "Playback")
            .unwrap()
            .rows
            .iter()
            .filter(|r| r.label.is_empty())
            .map(|r| r.value.as_str())
            .collect();
        assert_eq!(
            rows,
            [
                "audio codec not supported by this box",
                "bitrate is above the quality limit"
            ]
        );
        assert_eq!(
            info.value_in("HDR", "Handled as"),
            Some("tone mapped to SDR")
        );
        assert_eq!(info.value_in("HDR", "Output"), Some("SDR"));
        assert_eq!(
            info.value_in("HDR", "Why SDR"),
            Some("the TV did not report HDR10 support")
        );
    }

    fn desktop_hdr10(decision: HdrDecision, display: &str) -> PlaybackInfo {
        let s = hevc_hdr10();
        let r = reading();
        let mut inputs = base(Some(&s), &r, None);
        inputs.colour = Some(ColourInfo::new(VideoRange::Hdr10));
        inputs.hdr = HdrView {
            setting_auto: true,
            decision: Some(decision),
            link: None,
            kind: tv_core::hdr::DisplayKind::Monitor,
            display: Some(display.into()),
            ..HdrView::default()
        };
        PlaybackInfo::build(&inputs)
    }

    #[test]
    fn a_desktop_display_that_was_not_read_says_so_and_never_names_a_tv() {
        let info = desktop_hdr10(
            HdrDecision::Sdr(SdrReason::DisplayNotRead),
            "not read on this platform",
        );
        assert_eq!(info.value_in("HDR", "Output"), Some("SDR"));
        assert_eq!(
            info.value_in("HDR", "Why SDR"),
            Some("the display was not read on this platform")
        );
        assert_eq!(
            info.value_in("HDR", "Display"),
            Some("not read on this platform")
        );
        assert_eq!(info.value_in("HDR", "HDMI link"), None);
        assert!(!info.all_text().contains("TV"));
    }

    #[test]
    fn a_desktop_display_read_without_hdr10_says_the_display_did_not_report_it() {
        let info = desktop_hdr10(
            HdrDecision::Sdr(SdrReason::DisplayHasNoPq),
            "did not report HDR10",
        );
        assert_eq!(
            info.value_in("HDR", "Why SDR"),
            Some("the display did not report HDR10 support")
        );
        assert!(!info.all_text().contains("TV"));
    }

    #[test]
    fn a_decoder_that_drops_the_colour_says_so_and_is_not_called_tone_mapped() {
        let info = desktop_hdr10(
            HdrDecision::Sdr(SdrReason::DecoderDropsColour),
            "reports HDR10, up to 400 nits",
        );
        assert_eq!(
            info.value_in("HDR", "Why SDR"),
            Some("decoder path drops HDR metadata")
        );
        assert_eq!(
            info.value_in("HDR", "Handled as"),
            Some("HDR data lost before display")
        );
    }

    #[test]
    fn an_hdr_display_behind_a_window_without_pq_names_the_window() {
        let info = desktop_hdr10(
            HdrDecision::Sdr(SdrReason::SurfaceHasNoPq),
            "reports HDR10, up to 400 nits",
        );
        assert_eq!(info.value_in("HDR", "Output"), Some("SDR"));
        assert_eq!(
            info.value_in("HDR", "Why SDR"),
            Some("the window cannot ask for HDR on this system")
        );
        assert_eq!(
            info.value_in("HDR", "Display"),
            Some("reports HDR10, up to 400 nits")
        );
    }

    #[test]
    fn hdr_output_on_a_desktop_display_shows_pq_and_the_stream_metadata() {
        let s = hevc_hdr10();
        let r = reading();
        let mut inputs = base(Some(&s), &r, None);
        let mut colour = ColourInfo::new(VideoRange::Hdr10);
        colour.mastering = Some(tv_core::colour::MasteringDisplay {
            red: (0.68, 0.32),
            green: (0.265, 0.69),
            blue: (0.15, 0.06),
            white: (0.3127, 0.329),
            max_nits: 1000.0,
            min_nits: 0.0001,
        });
        colour.light = Some(tv_core::colour::ContentLight {
            max_content_nits: 1000.0,
            max_frame_average_nits: 400.0,
        });
        inputs.colour = Some(colour);
        inputs.hdr = HdrView {
            setting_auto: true,
            decision: Some(HdrDecision::Pq {
                link: HdrLink::Rgb10,
            }),
            link: None,
            kind: tv_core::hdr::DisplayKind::Monitor,
            display: Some("reports HDR10, up to 400 nits".into()),
            ..HdrView::default()
        };
        let info = PlaybackInfo::build(&inputs);
        assert_eq!(
            info.value_in("HDR", "Output"),
            Some("HDR10 PQ to the display")
        );
        assert_eq!(info.value_in("HDR", "Why SDR"), None);
        assert_eq!(
            info.value_in("HDR", "Mastering"),
            Some("0.0001 to 1000 nits")
        );
        assert_eq!(
            info.value_in("HDR", "Content light"),
            Some("MaxCLL 1000, MaxFALL 400 nits")
        );
        assert!(!info.all_text().contains("TV"));
    }

    fn ramped_hdr_output(decision: HdrDecision, ramp: &str) -> PlaybackInfo {
        let s = hevc_hdr10();
        let r = reading();
        let mut inputs = base(Some(&s), &r, None);
        inputs.colour = Some(ColourInfo::new(VideoRange::Hdr10));
        inputs.hdr = HdrView {
            setting_auto: true,
            decision: Some(decision),
            link: None,
            kind: tv_core::hdr::DisplayKind::Monitor,
            display: Some("reports HDR10, up to 400 nits".into()),
            output_ramp: Some(ramp.to_string()),
            ..HdrView::default()
        };
        PlaybackInfo::build(&inputs)
    }

    #[test]
    fn hdr_output_through_a_night_light_ramp_says_the_output_was_tinted() {
        let ramp = "DP-5 changes the HDR signal after the app (night light or gamma ramp): 203 nit grey is shown as R 203 G 39 B 5 nits";
        let info = ramped_hdr_output(
            HdrDecision::Pq {
                link: HdrLink::Rgb10,
            },
            ramp,
        );
        assert_eq!(info.value_in("HDR", "Output ramp"), Some(ramp));
    }

    #[test]
    fn a_ramp_row_is_not_shown_when_the_output_is_sdr() {
        let info = ramped_hdr_output(
            HdrDecision::Sdr(SdrReason::SettingOff),
            "DP-5 changes the HDR signal",
        );
        assert_eq!(info.value_in("HDR", "Output ramp"), None);
    }

    #[test]
    fn presented_hdr_is_shown_by_the_tv_and_never_called_tone_mapped() {
        let s = hevc_hdr10();
        let mut r = reading();
        r.presented = Some(lumina_video_core::player_api::PresentedReading {
            backend: "webos".into(),
            hardware: true,
            video_codec: "HEVC".into(),
            profile: Some("Main 10".into()),
            level: Some("5.1".into()),
            bit_depth: 10,
            chroma: Some("4:2:0"),
            size: (3840, 1604),
            frame_rate: Some(23.976),
            audio_codec: Some("eac3".into()),
            audio_plan: Default::default(),
            dolby_vision: None,
        });
        r.audio_out = Some(pcm_out(2));
        let t = eac3_track();
        let mut inputs = base(Some(&s), &r, Some(&t));
        inputs.hdr.decision = Some(HdrDecision::Sdr(SdrReason::DisplayHasNoPq));
        let info = PlaybackInfo::build(&inputs);
        assert_eq!(
            info.value_in("Video", "Decoder"),
            Some(
                "hwmedia webos hardware decoder, HEVC Main 10 level 5.1, 10 bit 4:2:0, 3840x1604, 23.976 fps"
            )
        );
        assert_eq!(
            info.value_in("HDR", "Handled as"),
            Some("shown by the TV as HDR10")
        );
        assert_eq!(
            info.value_in("HDR", "Output"),
            Some("the TV's own picture engine")
        );
        assert_eq!(info.value_in("HDR", "Why SDR"), None);
        assert_eq!(info.value_in("Audio", "Output"), Some("PCM stereo"));
        assert_eq!(info.value_in("Audio", "Passthrough"), Some("Off"));
        assert_eq!(info.value_in("Audio", "Output rate"), None);
        let opened = PipelineReading {
            audio_out: lumina_video_core::android_audio::opened_output(
                "eac3\t0\t48000\t6\taudio/eac3",
            ),
            ..PipelineReading::default()
        };
        let info = PlaybackInfo::build(&base(Some(&s), &opened, Some(&t)));
        assert_eq!(
            info.value_in("Audio", "Output"),
            Some("Dolby Digital Plus bitstream, 5.1")
        );
        assert_eq!(info.value_in("Audio", "Passthrough"), Some("On"));
        assert_eq!(info.value_in("Audio", "Output rate"), Some("48 kHz"));
    }

    const AUDIO_VALUE_CHARS: usize = 48;

    #[test]
    fn audio_rows_say_what_is_really_playing_in_one_short_line_each() {
        let s = hevc_hdr10();
        let t = eac3_track();
        for (passthrough, atmos, output, state) in [
            (true, false, "Dolby Digital Plus bitstream, 5.1", "On"),
            (true, true, "Dolby Digital Plus Atmos bitstream, 5.1", "On"),
            (false, false, "PCM stereo", "Off"),
        ] {
            let mut r = reading();
            let mut presented = lumina_video_core::player_api::PresentedReading::describe(
                "webos",
                true,
                "hevc",
                (3840, 1604),
                Some(23.976),
                Default::default(),
            );
            r.audio_out = Some(lumina_video_core::player_api::AudioOut {
                passthrough,
                codec: "Dolby Digital Plus".into(),
                channels: if passthrough { 6 } else { 2 },
                atmos,
                sample_rate: None,
            });
            presented.audio_plan = lumina_video_core::player_api::AudioPlanReading {
                playing: Some("Dolby Digital Plus 5.1, passthrough, lossy bitstream".into()),
                tried: vec![
                    "TrueHD 7.1 passthrough: the platform pipeline takes only: opus, pcm_s16le, ac3, eac3, dts".into(),
                ],
            };
            r.presented = Some(presented);
            let info = PlaybackInfo::build(&base(Some(&s), &r, Some(&t)));
            assert_eq!(info.value_in("Audio", "Output"), Some(output));
            assert_eq!(info.value_in("Audio", "Passthrough"), Some(state));
            let audio = info
                .left
                .iter()
                .chain(info.right.iter())
                .find(|s| s.title == "Audio")
                .expect("an audio section");
            for row in &audio.rows {
                assert!(
                    row.value.chars().count() <= AUDIO_VALUE_CHARS,
                    "{}: {:?} is too long for one row",
                    row.label,
                    row.value
                );
                assert!(
                    !["Audio", "Playing", "Tried"].contains(&row.label.as_str()),
                    "the {} row belongs in Playback options, not here",
                    row.label
                );
            }
        }
    }

    #[test]
    fn dolby_vision_profile_5_is_mapped_by_tvbench_and_never_called_dolby_output() {
        let mut s = hevc_hdr10();
        let dovi = DoviInfo::from_jellyfin(Some(5), Some(6), Some(0)).unwrap();
        let colour = ColourInfo::with_dovi(dovi, VideoRange::DolbyVision);
        s.colour = Some(colour);
        let r = reading();
        let t = eac3_track();
        let info = PlaybackInfo::build(&base(Some(&s), &r, Some(&t)));
        assert_eq!(
            info.value_in("HDR", "Range"),
            Some("Dolby Vision profile 5")
        );
        assert_eq!(
            info.value_in("HDR", "Handled as"),
            Some("mapped by tvbench to HDR10")
        );
        assert_eq!(info.value_in("HDR", "Output"), Some("HDR10 PQ over HDMI"));
        assert!(!info.all_text().contains("Dolby Vision output"));
    }

    #[test]
    fn dolby_vision_profile_8_1_plays_its_hdr10_base() {
        let mut s = hevc_hdr10();
        let dovi = DoviInfo::from_jellyfin(Some(8), Some(6), Some(1)).unwrap();
        s.colour = Some(ColourInfo::with_dovi(dovi, VideoRange::DolbyVisionHdr10));
        let r = reading();
        let info = PlaybackInfo::build(&base(Some(&s), &r, None));
        assert_eq!(
            info.value_in("HDR", "Range"),
            Some("Dolby Vision profile 8.1, HDR10 base layer")
        );
        assert_eq!(info.value_in("HDR", "Handled as"), Some("plays as HDR10"));
    }

    #[test]
    fn a_stream_with_unknown_fields_says_unknown_and_hides_what_it_cannot_know() {
        let r = PipelineReading::default();
        let mut inputs = base(None, &r, None);
        inputs.colour = None;
        inputs.hdr = HdrView::default();
        inputs.source_url = None;
        let info = PlaybackInfo::build(&inputs);
        assert_eq!(info.value_in("Playback", "Play mode"), Some(UNKNOWN));
        assert_eq!(info.value_in("Playback", "Container"), Some(UNKNOWN));
        assert_eq!(info.value_in("Video", "Codec"), Some(UNKNOWN));
        assert_eq!(info.value_in("Video", "Source"), Some(UNKNOWN));
        assert_eq!(info.value_in("Video", "Decoded"), None);
        assert_eq!(info.value_in("Video", "Frames"), None);
        assert_eq!(info.value_in("Video", "Playing at"), None);
        assert_eq!(info.value_in("Video", "Decoder"), Some(UNKNOWN));
        assert_eq!(info.value_in("HDR", "Range"), Some(UNKNOWN));
        assert_eq!(info.value_in("HDR", "Output"), Some(UNKNOWN));
        assert_eq!(info.value_in("HDR", "Verified"), None);
        assert_eq!(info.value_in("Audio", "Track"), Some(UNKNOWN));
        assert_eq!(info.value_in("Audio", "Output"), Some(UNKNOWN));
        assert_eq!(info.value_in("Audio", "Passthrough"), Some(UNKNOWN));
        assert_eq!(info.value_in("Network", "Source"), Some(UNKNOWN));
        assert_eq!(info.value_in("Network", "Buffer"), Some(UNKNOWN));
        assert_eq!(info.value_in("Network", "Last 10 s"), None);
    }

    #[test]
    fn a_seven_one_track_on_a_stereo_sink_shows_the_downmix_and_why_it_was_picked() {
        let s = hevc_hdr10();
        let mut r = reading();
        r.audio_out = Some(pcm_out(2));
        let mut t = eac3_track();
        t.channels = Some(8);
        let mut default = Track::new(0, "audio");
        default.default = true;
        default.unavailable = Some("No decoder for TrueHD".into());
        let mut inputs = base(Some(&s), &r, Some(&t));
        inputs.audio_pick = audio_pick_reason(&[default, t.clone()]);
        let info = PlaybackInfo::build(&inputs);
        assert_eq!(info.value_in("Audio", "Output"), Some("PCM stereo"));
        assert_eq!(info.value_in("Audio", "Downmix"), Some("7.1 to stereo"));
        assert_eq!(
            info.value_in("Audio", "Picked"),
            Some("the default track cannot be played, No decoder for TrueHD")
        );
    }

    #[test]
    fn subtitles_say_burned_in_or_rendered_here() {
        let s = hevc_hdr10();
        let r = reading();
        let mut inputs = base(Some(&s), &r, None);
        inputs.subtitle = Some(SubtitleView {
            label: "English".into(),
            codec: Some("subrip".into()),
            external: false,
        });
        let info = PlaybackInfo::build(&inputs);
        assert_eq!(info.value_in("Subtitles", "Track"), Some("English"));
        assert_eq!(info.value_in("Subtitles", "Format"), Some("subrip"));
        assert_eq!(info.value_in("Subtitles", "Drawn"), Some("rendered here"));
        let report = PlayReport {
            method: Some(PlayMethod::Transcode),
            reasons: vec!["SubtitleCodecNotSupported".into()],
            ..PlayReport::unknown()
        };
        inputs.report = Some(&report);
        let info = PlaybackInfo::build(&inputs);
        assert_eq!(
            info.value_in("Subtitles", "Drawn"),
            Some("burned in by the server")
        );
    }

    #[test]
    fn no_token_or_key_reaches_any_row() {
        let s = hevc_hdr10();
        let r = reading();
        let t = eac3_track();
        let mut inputs = base(Some(&s), &r, Some(&t));
        inputs.source_url = Some(
            "https://user:hunter2@media.example.org/Videos/1/master.m3u8?ApiKey=SECRET123&api_key=SECRET123",
        );
        let info = PlaybackInfo::build(&inputs);
        let text = info.all_text();
        for needle in [
            "SECRET123",
            "hunter2",
            "ApiKey",
            "api_key",
            "user:",
            "master.m3u8",
            "?",
        ] {
            assert!(!text.contains(needle), "{needle} leaked into {text}");
        }
        assert_eq!(
            info.value_in("Network", "Source"),
            Some("media.example.org")
        );
    }

    #[test]
    fn an_xtream_playlist_url_shows_only_the_host_in_the_info_panel() {
        let s = hevc_hdr10();
        let r = reading();
        let t = eac3_track();
        let mut inputs = base(Some(&s), &r, Some(&t));
        inputs.source_url =
            Some("http://bob:pw1@iptv.example:8080/live/bob/pw1/101.ts?username=bob&password=pw1");
        let text = PlaybackInfo::build(&inputs).all_text();
        for needle in ["bob", "pw1", "username", "password", "/live"] {
            assert!(!text.contains(needle), "{needle} leaked into {text}");
        }
        assert!(text.contains("iptv.example:8080"));
    }

    #[test]
    fn hosts_come_from_urls_and_local_paths_say_local() {
        assert_eq!(
            host_of("http://10.0.0.5:8096/a?b=c"),
            Some("10.0.0.5:8096".into())
        );
        assert_eq!(host_of("https://u:p@h.example/x"), Some("h.example".into()));
        assert_eq!(source_label(Some("file:///media/a.mkv")), "local file");
        assert_eq!(source_label(Some("/media/a.mkv")), "local file");
        assert_eq!(source_label(None), UNKNOWN);
    }

    const LIVE_URL: &str = "http://10.100.2.228:8875/?src=1&freq=10788&pol=v&ro=0.35&msys=dvbs2&mtype=8psk&plts=on&sr=23000&pids=0,17,18,256";

    fn live_inputs<'a>(reading: &'a PipelineReading) -> Inputs<'a> {
        let mut i = base(None, reading, None);
        i.live = true;
        i.source_url = Some(LIVE_URL);
        i.colour = None;
        i.signal = Some(tv_core::media::SignalReading {
            locked: true,
            strength: 82,
            quality: 80,
        });
        i
    }

    fn live_reading() -> PipelineReading {
        PipelineReading {
            decoded_size: Some((1920, 1080)),
            fps: Some(50.32),
            facts: Some(lumina_video_core::stream_scan::StreamFacts {
                video_codec: Some("h264".into()),
                profile: Some("High".into()),
                level: Some(4.0),
                width: Some(1920),
                height: Some(1080),
                frame_rate: Some(25.0),
                interlace: Some(lumina_video_core::stream_scan::Interlace::TopFirst),
                bitrate: Some(7_400_000),
                ..Default::default()
            }),
            scan: Some(lumina_video_core::stream_scan::Interlace::TopFirst),
            deinterlaced: Some(lumina_video_core::player_api::DeinterlaceReading {
                method: "motion adaptive",
                cost_ms: Some(1.5),
                frame_fps: 25.16,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn a_live_channel_fills_container_codec_source_bitrate_and_the_chip_from_the_stream() {
        let r = live_reading();
        let mut i = live_inputs(&r);
        i.container = Some("mpegts".into());
        let info = PlaybackInfo::build(&i);
        assert_eq!(
            info.value_in("Playback", "Play mode"),
            Some("Live, satellite")
        );
        assert_eq!(info.value_in("Playback", "Container"), Some("MPEG-TS"));
        assert_eq!(info.value_in("Video", "Codec"), Some("H.264 High level 4"));
        assert_eq!(
            info.value_in("Video", "Source"),
            Some("1920x1080 at 25 fps")
        );
        assert_eq!(info.value_in("Video", "Bitrate"), Some("7.4 Mbps"));
        assert_eq!(
            info.value_in("Video", "Scan"),
            Some("Interlaced, top field first, deinterlaced")
        );
        assert_eq!(
            info.value_in("Video", "Playing at"),
            Some("50.32 fps shown, 25i source, deinterlaced")
        );
        assert_eq!(
            info.value_in("Network", "Transponder"),
            Some("10788 MHz V, 23000 ks/s")
        );
        for (section, label) in [
            ("Playback", "Container"),
            ("Video", "Codec"),
            ("Video", "Source"),
            ("Video", "Bitrate"),
            ("Playback", "Play mode"),
        ] {
            assert_ne!(info.value_in(section, label), Some("unknown"), "{label}");
        }
    }

    #[test]
    fn the_signal_row_fits_in_the_value_column() {
        let r = live_reading();
        let info = PlaybackInfo::build(&live_inputs(&r));
        let value = info.value_in("Network", "Signal").unwrap();
        assert_eq!(value, "82 percent, quality 80, locked");
        assert!(value.chars().count() <= 32);
        assert!(!value.contains('%'));
    }

    #[test]
    fn an_interlaced_stream_with_deinterlacing_off_says_it_is_not_deinterlaced() {
        let mut r = live_reading();
        r.deinterlaced = None;
        r.fps = Some(25.16);
        let info = PlaybackInfo::build(&live_inputs(&r));
        assert_eq!(
            info.value_in("Video", "Scan"),
            Some("Interlaced, top field first, not deinterlaced")
        );
        assert_eq!(info.value_in("Video", "Playing at"), Some("25.16 fps"));
        assert_eq!(info.value_in("Video", "Deinterlacer"), None);
    }

    #[test]
    fn a_progressive_stream_says_progressive() {
        let mut r = live_reading();
        r.deinterlaced = None;
        r.scan = Some(lumina_video_core::stream_scan::Interlace::None);
        let info = PlaybackInfo::build(&live_inputs(&r));
        assert_eq!(info.value_in("Video", "Scan"), Some("Progressive"));
    }

    #[test]
    fn the_live_label_follows_the_delivery_system() {
        assert_eq!(live_label(Some(LIVE_URL)), "Live, satellite");
        assert_eq!(live_label(Some("http://hd/auto/v5")), "Live");
        assert_eq!(live_label(None), "Live");
    }
}
