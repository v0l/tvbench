use serde_json::{Value, json};
use tv_core::media::{MediaItem, MediaKind};
use tv_providers::jellyfin::{Flavor, Jellyfin};

const ATMOS: &str = include_str!("data/jellyfin_atmos_item.json");
const REAL: &str = include_str!("data/jellyfin_12_4_real_item.json");

fn provider(flavor: Flavor) -> Jellyfin {
    Jellyfin::with_flavor(flavor, "jf", "Test", "http://127.0.0.1:1", "badges-test")
}

fn texts(item: &MediaItem) -> Vec<String> {
    item.badges().badges.into_iter().map(|b| b.text).collect()
}

#[test]
fn a_recorded_atmos_item_maps_to_resolution_hdr_audio_and_codec_badges() {
    let v: Value = serde_json::from_str(ATMOS).unwrap();
    for flavor in [Flavor::Jellyfin, Flavor::Emby] {
        let item = provider(flavor).to_item(&v).unwrap();
        assert_eq!(item.kind, MediaKind::Movie);
        let video = item.media.video.as_ref().unwrap();
        assert_eq!((video.width, video.height), (Some(3840), Some(1608)));
        assert_eq!(item.media.audio.len(), 2);
        assert_eq!(item.media.audio[1].spatial, None);
        assert_eq!(
            texts(&item),
            ["4K", "HDR10", "Dolby Atmos 7.1", "HEVC", "SDH"]
        );
    }
}

#[test]
fn a_truehd_stream_without_the_spatial_flag_or_title_is_not_atmos() {
    let mut v: Value = serde_json::from_str(ATMOS).unwrap();
    let audio = &mut v["MediaSources"][0]["MediaStreams"][1];
    audio["AudioSpatialFormat"] = json!("None");
    audio["DisplayTitle"] = json!("English - Dolby TrueHD - 7.1");
    audio["Profile"] = Value::Null;
    let item = provider(Flavor::Jellyfin).to_item(&v).unwrap();
    assert!(texts(&item).contains(&"TrueHD 7.1".to_string()));
    assert!(!texts(&item).iter().any(|t| t.contains("Atmos")));
}

#[test]
fn a_real_jellyfin_12_4_response_maps_to_4k_and_truehd_5_1_without_atmos() {
    let v: Value = serde_json::from_str(REAL).unwrap();
    for flavor in [Flavor::Jellyfin, Flavor::Emby] {
        let item = provider(flavor).to_item(&v).unwrap();
        assert_eq!(texts(&item), ["4K", "TrueHD 5.1", "HEVC"]);
        assert_eq!(item.media.audio.len(), 2);
        assert!(item.media.audio.iter().all(|a| a.spatial.is_none()));
    }
}

#[test]
fn the_spatial_flag_alone_marks_atmos_and_dts_x() {
    let mut v: Value = serde_json::from_str(ATMOS).unwrap();
    let audio = &mut v["MediaSources"][0]["MediaStreams"][1];
    audio["DisplayTitle"] = json!("English - 7.1");
    audio["Profile"] = Value::Null;
    let item = provider(Flavor::Jellyfin).to_item(&v).unwrap();
    assert!(texts(&item).contains(&"Dolby Atmos 7.1".to_string()));

    let audio = &mut v["MediaSources"][0]["MediaStreams"][1];
    audio["Codec"] = json!("dts");
    audio["AudioSpatialFormat"] = json!("DTSX");
    let item = provider(Flavor::Jellyfin).to_item(&v).unwrap();
    assert!(texts(&item).contains(&"DTS:X 7.1".to_string()));
}

#[test]
fn a_provider_that_does_not_know_leaves_the_fields_empty_and_shows_no_badges() {
    let v = json!({"Id": "x1", "Type": "Movie", "Name": "Bare"});
    let item = provider(Flavor::Jellyfin).to_item(&v).unwrap();
    assert!(item.media.is_empty());
    assert!(item.badges().badges.is_empty());

    let v = json!({"Id": "x2", "Type": "Movie", "Name": "Odd",
    "MediaSources": [{"MediaStreams": [
        {"Type": "Video", "Codec": "mpeg4"},
        {"Type": "Audio"}
    ]}]});
    let item = provider(Flavor::Emby).to_item(&v).unwrap();
    assert!(item.badges().badges.is_empty());
}

#[test]
fn an_old_cached_item_without_media_info_still_deserialises() {
    let item = MediaItem::new(
        tv_core::media::MediaId::new("a", "b"),
        MediaKind::Movie,
        "x",
    );
    let mut v = serde_json::to_value(&item).unwrap();
    v.as_object_mut().unwrap().remove("media");
    let back: MediaItem = serde_json::from_value(v).unwrap();
    assert!(back.media.is_empty());
}
