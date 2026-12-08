use tv_core::colour::{ContentLight, MasteringDisplay};
use tv_core::hdr::{HdrDecision, HdrLink};

pub trait DrmConnector {
    fn enum_value(&self, property: &str, name: &str) -> Option<u64>;
    fn has_property(&self, property: &str) -> bool;
    fn create_blob(&mut self, bytes: &[u8]) -> Result<u32, String>;
    fn set_property(&mut self, property: &str, value: u64) -> Result<(), String>;
    fn commit(&mut self) -> Result<(), String> {
        Ok(())
    }
}

pub const EOTF_TRADITIONAL_SDR: u8 = 0;
pub const EOTF_ST2084: u8 = 2;
pub const BLOB_LEN: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrMetadata {
    pub eotf: u8,
    pub mastering: Option<MasteringDisplay>,
    pub light: Option<ContentLight>,
}

impl HdrMetadata {
    pub fn pq(mastering: Option<MasteringDisplay>, light: Option<ContentLight>) -> HdrMetadata {
        HdrMetadata {
            eotf: EOTF_ST2084,
            mastering,
            light,
        }
    }

    pub fn sdr() -> HdrMetadata {
        HdrMetadata {
            eotf: EOTF_TRADITIONAL_SDR,
            mastering: None,
            light: None,
        }
    }

    pub fn blob(&self) -> [u8; BLOB_LEN] {
        let mut b = [0u8; BLOB_LEN];
        let put = |b: &mut [u8; BLOB_LEN], at: usize, v: u16| {
            b[at..at + 2].copy_from_slice(&v.to_le_bytes());
        };
        b[0..4].copy_from_slice(&0u32.to_le_bytes());
        b[4] = self.eotf;
        b[5] = 0;
        let chroma = |v: f32| (v * 50_000.0).round().clamp(0.0, 50_000.0) as u16;
        if let Some(m) = &self.mastering {
            put(&mut b, 6, chroma(m.red.0));
            put(&mut b, 8, chroma(m.red.1));
            put(&mut b, 10, chroma(m.green.0));
            put(&mut b, 12, chroma(m.green.1));
            put(&mut b, 14, chroma(m.blue.0));
            put(&mut b, 16, chroma(m.blue.1));
            put(&mut b, 18, chroma(m.white.0));
            put(&mut b, 20, chroma(m.white.1));
            put(&mut b, 22, m.max_nits.round().clamp(0.0, 65_535.0) as u16);
            put(
                &mut b,
                24,
                (m.min_nits * 10_000.0).round().clamp(0.0, 65_535.0) as u16,
            );
        }
        if let Some(l) = &self.light {
            put(
                &mut b,
                26,
                l.max_content_nits.round().clamp(0.0, 65_535.0) as u16,
            );
            put(
                &mut b,
                28,
                l.max_frame_average_nits.round().clamp(0.0, 65_535.0) as u16,
            );
        }
        b
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyError {
    MissingProperty(&'static str),
    MissingValue(&'static str),
    Device(String),
}

pub fn colorspace_name(link: HdrLink) -> &'static str {
    match link {
        HdrLink::Ycbcr422 | HdrLink::Ycbcr420 => "BT2020_YCC",
        _ => "BT2020_RGB",
    }
}

pub fn apply_decision(
    dev: &mut dyn DrmConnector,
    decision: HdrDecision,
    mastering: Option<MasteringDisplay>,
    light: Option<ContentLight>,
) -> Result<(), ApplyError> {
    if !dev.has_property("HDR_OUTPUT_METADATA") {
        return Err(ApplyError::MissingProperty("HDR_OUTPUT_METADATA"));
    }
    if !dev.has_property("Colorspace") {
        return Err(ApplyError::MissingProperty("Colorspace"));
    }
    let (space_name, metadata) = match decision {
        HdrDecision::Pq { link } => (colorspace_name(link), HdrMetadata::pq(mastering, light)),
        HdrDecision::Sdr(_) => ("Default", HdrMetadata::sdr()),
    };
    let space = dev
        .enum_value("Colorspace", space_name)
        .ok_or(ApplyError::MissingValue("Colorspace"))?;
    let blob = if decision.is_hdr() {
        dev.create_blob(&metadata.blob())
            .map_err(ApplyError::Device)? as u64
    } else {
        0
    };
    dev.set_property("HDR_OUTPUT_METADATA", blob)
        .map_err(ApplyError::Device)?;
    dev.set_property("Colorspace", space)
        .map_err(ApplyError::Device)
}

#[derive(Default)]
pub struct FakeConnector {
    pub properties: Vec<String>,
    pub enums: Vec<(String, String, u64)>,
    pub blobs: Vec<Vec<u8>>,
    pub writes: Vec<(String, u64)>,
    pub fail_writes: bool,
}

impl FakeConnector {
    pub fn vc4_hdmi() -> FakeConnector {
        FakeConnector {
            properties: vec!["Colorspace".into(), "HDR_OUTPUT_METADATA".into()],
            enums: [
                ("Default", 0),
                ("BT709_YCC", 2),
                ("BT2020_RGB", 9),
                ("BT2020_YCC", 10),
            ]
            .iter()
            .map(|(n, v)| ("Colorspace".to_string(), n.to_string(), *v))
            .collect(),
            ..FakeConnector::default()
        }
    }
}

impl DrmConnector for FakeConnector {
    fn enum_value(&self, property: &str, name: &str) -> Option<u64> {
        self.enums
            .iter()
            .find(|(p, n, _)| p == property && n == name)
            .map(|(_, _, v)| *v)
    }

    fn has_property(&self, property: &str) -> bool {
        self.properties.iter().any(|p| p == property)
    }

    fn create_blob(&mut self, bytes: &[u8]) -> Result<u32, String> {
        self.blobs.push(bytes.to_vec());
        Ok(self.blobs.len() as u32 + 100)
    }

    fn set_property(&mut self, property: &str, value: u64) -> Result<(), String> {
        if self.fail_writes {
            return Err("EACCES".into());
        }
        self.writes.push((property.to_string(), value));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tv_core::colour::ColourInfo;
    use tv_core::hdr::SdrReason;

    fn hdr10() -> ColourInfo {
        ColourInfo::from_caps(
            Some("bt2100-pq"),
            Some("34000:16000:13250:34500:7500:3000:15635:16450:10000000:1"),
            Some("1000:400"),
        )
        .unwrap()
    }

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }

    #[test]
    fn the_blob_follows_the_kernel_hdr_output_metadata_layout() {
        let c = hdr10();
        let b = HdrMetadata::pq(c.mastering, c.light).blob();
        assert_eq!(b.len(), 32);
        assert_eq!(&b[0..4], &[0, 0, 0, 0]);
        assert_eq!(b[4], 2);
        assert_eq!(b[5], 0);
        assert_eq!(u16_at(&b, 6), 34_000);
        assert_eq!(u16_at(&b, 8), 16_000);
        assert_eq!(u16_at(&b, 10), 13_250);
        assert_eq!(u16_at(&b, 12), 34_500);
        assert_eq!(u16_at(&b, 14), 7_500);
        assert_eq!(u16_at(&b, 16), 3_000);
        assert_eq!(u16_at(&b, 18), 15_635);
        assert_eq!(u16_at(&b, 20), 16_450);
        assert_eq!(u16_at(&b, 22), 1000);
        assert_eq!(u16_at(&b, 24), 1);
        assert_eq!(u16_at(&b, 26), 1000);
        assert_eq!(u16_at(&b, 28), 400);
    }

    #[test]
    fn a_pq_decision_writes_the_blob_then_the_colourspace_in_rgb() {
        let mut d = FakeConnector::vc4_hdmi();
        let c = hdr10();
        apply_decision(
            &mut d,
            HdrDecision::Pq {
                link: HdrLink::Rgb10,
            },
            c.mastering,
            c.light,
        )
        .unwrap();
        assert_eq!(d.blobs.len(), 1);
        assert_eq!(
            d.writes,
            vec![
                ("HDR_OUTPUT_METADATA".to_string(), 101),
                ("Colorspace".to_string(), 9)
            ]
        );
    }

    #[test]
    fn four_k_sixty_on_a_subsampled_link_asks_for_bt2020_ycc() {
        let mut d = FakeConnector::vc4_hdmi();
        apply_decision(
            &mut d,
            HdrDecision::Pq {
                link: HdrLink::Ycbcr422,
            },
            None,
            None,
        )
        .unwrap();
        assert_eq!(d.writes[1], ("Colorspace".to_string(), 10));
    }

    #[test]
    fn going_back_to_sdr_clears_the_blob_and_the_colourspace() {
        let mut d = FakeConnector::vc4_hdmi();
        apply_decision(
            &mut d,
            HdrDecision::Sdr(SdrReason::ContentIsSdr),
            None,
            None,
        )
        .unwrap();
        assert!(d.blobs.is_empty());
        assert_eq!(
            d.writes,
            vec![
                ("HDR_OUTPUT_METADATA".to_string(), 0),
                ("Colorspace".to_string(), 0)
            ]
        );
    }

    #[test]
    fn a_connector_without_the_properties_is_reported_not_written() {
        let mut d = FakeConnector::default();
        let e = apply_decision(
            &mut d,
            HdrDecision::Pq {
                link: HdrLink::Rgb10,
            },
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(e, ApplyError::MissingProperty("HDR_OUTPUT_METADATA"));
        assert!(d.writes.is_empty());
    }

    #[test]
    fn a_refused_write_is_an_error() {
        let mut d = FakeConnector::vc4_hdmi();
        d.fail_writes = true;
        let e = apply_decision(
            &mut d,
            HdrDecision::Pq {
                link: HdrLink::Rgb10,
            },
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(e, ApplyError::Device("EACCES".into()));
    }
}
