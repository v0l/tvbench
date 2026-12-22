use tv_core::media_policy::decode_attempts::{StreamNeed, normal_codec};

pub fn from_stream(info: &tv_core::playback::StreamInfo) -> Option<StreamNeed> {
    Some(StreamNeed {
        codec: normal_codec(info.video_codec.as_deref()?),
        profile: info.video_profile.clone(),
        bit_depth: info.bit_depth.unwrap_or(8),
        width: info.width.filter(|w| *w > 0)?,
        height: info.height.filter(|h| *h > 0)?,
        level: info.video_level,
    })
}

pub fn from_item(
    item: &tv_core::media::MediaItem,
    colour: Option<&tv_core::colour::ColourInfo>,
) -> Option<StreamNeed> {
    let video = item.media.video.as_ref()?;
    let hdr = colour
        .or(item.colour.as_ref())
        .is_some_and(|c| c.range.is_hdr());
    Some(StreamNeed {
        codec: normal_codec(video.codec.as_deref()?),
        profile: None,
        bit_depth: if hdr { 10 } else { 8 },
        width: video.width.filter(|w| *w > 0)?,
        height: video.height.filter(|h| *h > 0)?,
        level: None,
    })
}
