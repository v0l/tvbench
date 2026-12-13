use crate::direct_display::DrmDevice;
use crate::display_backend::{OutputMode, PixelFormat};
use crate::drm_hdr::DrmConnector;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropInfo {
    pub name: String,
    pub id: u32,
    pub enums: Vec<(String, u64)>,
}

pub trait KmsIo {
    fn connector_properties(&mut self) -> Result<Vec<PropInfo>, String>;
    fn create_blob(&mut self, bytes: &[u8]) -> Result<u32, String>;
    fn destroy_blob(&mut self, id: u32);
    fn commit_connector(&mut self, writes: &[(u32, u64)]) -> Result<(), String>;
    fn current_mode(&mut self) -> Option<OutputMode>;
    fn edid(&mut self) -> Option<Vec<u8>>;
}

pub fn mode_from_timings(
    width: u32,
    height: u32,
    clock_khz: u32,
    htotal: u32,
    vtotal: u32,
) -> OutputMode {
    let area = (htotal as u64 * vtotal as u64).max(1);
    OutputMode {
        width,
        height,
        refresh_mhz: (clock_khz as u64 * 1_000_000 / area) as u32,
        pixel_clock_khz: clock_khz as u64,
    }
}

pub struct KmsConnector<I> {
    io: I,
    props: Vec<PropInfo>,
    staged: Vec<(u32, u64)>,
    live_blob: Option<u32>,
    staged_blob: Option<u32>,
}

impl<I: KmsIo> KmsConnector<I> {
    pub fn new(mut io: I) -> Result<KmsConnector<I>, String> {
        let props = io.connector_properties()?;
        Ok(KmsConnector {
            io,
            props,
            staged: Vec::new(),
            live_blob: None,
            staged_blob: None,
        })
    }

    pub fn io(&self) -> &I {
        &self.io
    }

    pub fn io_mut(&mut self) -> &mut I {
        &mut self.io
    }

    pub fn edid(&mut self) -> Option<Vec<u8>> {
        self.io.edid()
    }

    pub fn display_capability(&mut self) -> Option<lumina_video_core::display_probe::EdidHdr> {
        lumina_video_core::display_probe::parse_edid_hdr(&self.io.edid()?)
    }

    fn prop(&self, name: &str) -> Option<&PropInfo> {
        self.props.iter().find(|p| p.name == name)
    }

    pub fn refresh_properties(&mut self) -> Result<(), String> {
        self.props = self.io.connector_properties()?;
        Ok(())
    }
}

impl<I: KmsIo> DrmConnector for KmsConnector<I> {
    fn enum_value(&self, property: &str, name: &str) -> Option<u64> {
        self.prop(property)?
            .enums
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| *v)
    }

    fn has_property(&self, property: &str) -> bool {
        self.prop(property).is_some()
    }

    fn create_blob(&mut self, bytes: &[u8]) -> Result<u32, String> {
        let id = self.io.create_blob(bytes)?;
        if let Some(old) = self.staged_blob.replace(id) {
            self.io.destroy_blob(old);
        }
        Ok(id)
    }

    fn set_property(&mut self, property: &str, value: u64) -> Result<(), String> {
        let id = self
            .prop(property)
            .ok_or_else(|| format!("no property {property}"))?
            .id;
        match self.staged.iter_mut().find(|(p, _)| *p == id) {
            Some(slot) => slot.1 = value,
            None => self.staged.push((id, value)),
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<(), String> {
        let writes = std::mem::take(&mut self.staged);
        let staged_blob = self.staged_blob.take();
        if writes.is_empty() {
            return Ok(());
        }
        match self.io.commit_connector(&writes) {
            Ok(()) => {
                if let Some(old) = self.live_blob.take() {
                    self.io.destroy_blob(old);
                }
                self.live_blob = staged_blob;
                Ok(())
            }
            Err(e) => {
                if let Some(b) = staged_blob {
                    self.io.destroy_blob(b);
                }
                Err(e)
            }
        }
    }
}

impl<I: KmsIo> DrmDevice for KmsConnector<I> {
    fn connected_mode(&self) -> Option<OutputMode> {
        None
    }

    fn flip(&mut self, _format: PixelFormat) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeKms {
    pub properties: Vec<PropInfo>,
    pub mode: Option<OutputMode>,
    pub edid: Option<Vec<u8>>,
    pub blobs: Vec<(u32, Vec<u8>)>,
    pub destroyed: Vec<u32>,
    pub commits: Vec<Vec<(u32, u64)>>,
    pub fail_commit: bool,
}

impl FakeKms {
    pub fn vc4_hdmi() -> FakeKms {
        let prop = |name: &str, id: u32, enums: &[(&str, u64)]| PropInfo {
            name: name.into(),
            id,
            enums: enums.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
        };
        FakeKms {
            properties: vec![
                prop("CRTC_ID", 20, &[]),
                prop(
                    "Colorspace",
                    31,
                    &[
                        ("Default", 0),
                        ("BT709_YCC", 2),
                        ("BT2020_RGB", 9),
                        ("BT2020_YCC", 10),
                    ],
                ),
                prop("HDR_OUTPUT_METADATA", 32, &[]),
                prop("max bpc", 33, &[]),
            ],
            mode: Some(mode_from_timings(3840, 2160, 297_000, 4400, 2250)),
            ..FakeKms::default()
        }
    }
}

impl KmsIo for FakeKms {
    fn connector_properties(&mut self) -> Result<Vec<PropInfo>, String> {
        Ok(self.properties.clone())
    }

    fn create_blob(&mut self, bytes: &[u8]) -> Result<u32, String> {
        let id = 200 + self.blobs.len() as u32;
        self.blobs.push((id, bytes.to_vec()));
        Ok(id)
    }

    fn destroy_blob(&mut self, id: u32) {
        self.destroyed.push(id);
    }

    fn commit_connector(&mut self, writes: &[(u32, u64)]) -> Result<(), String> {
        if self.fail_commit {
            return Err("EINVAL".into());
        }
        self.commits.push(writes.to_vec());
        Ok(())
    }

    fn current_mode(&mut self) -> Option<OutputMode> {
        self.mode
    }

    fn edid(&mut self) -> Option<Vec<u8>> {
        self.edid.clone()
    }
}

pub struct KmsDevice<I> {
    kms: KmsConnector<I>,
    mode: Option<OutputMode>,
}

impl<I: KmsIo> KmsDevice<I> {
    pub fn new(mut io: I) -> Result<KmsDevice<I>, String> {
        let mode = io.current_mode();
        Ok(KmsDevice {
            kms: KmsConnector::new(io)?,
            mode,
        })
    }

    pub fn kms(&mut self) -> &mut KmsConnector<I> {
        &mut self.kms
    }

    pub fn refresh_mode(&mut self) {
        self.mode = self.kms.io_mut().current_mode();
    }
}

impl<I: KmsIo> DrmConnector for KmsDevice<I> {
    fn enum_value(&self, property: &str, name: &str) -> Option<u64> {
        self.kms.enum_value(property, name)
    }

    fn has_property(&self, property: &str) -> bool {
        self.kms.has_property(property)
    }

    fn create_blob(&mut self, bytes: &[u8]) -> Result<u32, String> {
        self.kms.create_blob(bytes)
    }

    fn set_property(&mut self, property: &str, value: u64) -> Result<(), String> {
        self.kms.set_property(property, value)
    }

    fn commit(&mut self) -> Result<(), String> {
        self.kms.commit()
    }
}

impl<I: KmsIo> DrmDevice for KmsDevice<I> {
    fn connected_mode(&self) -> Option<OutputMode> {
        self.mode
    }

    fn flip(&mut self, _format: PixelFormat) -> Result<(), String> {
        Ok(())
    }

    fn refresh(&mut self) {
        self.refresh_mode();
        self.kms.refresh_properties().ok();
    }
}

#[cfg(target_os = "linux")]
pub mod real {
    #![allow(unsafe_code)]

    use std::os::fd::{AsFd, BorrowedFd, FromRawFd, OwnedFd};

    use drm::Device as _;
    use drm::control::{
        AtomicCommitFlags, Device as ControlDevice, ModeTypeFlags, atomic::AtomicModeReq,
        connector, property,
    };

    use super::{KmsIo, PropInfo, mode_from_timings};
    use crate::display_backend::OutputMode;

    pub struct Card(OwnedFd);

    impl AsFd for Card {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }

    impl drm::Device for Card {}
    impl ControlDevice for Card {}

    pub struct DrmKms {
        card: Card,
        connector: connector::Handle,
    }

    impl DrmKms {
        pub fn from_seat_fd(seat_fd: i32) -> Result<DrmKms, String> {
            let dup = unsafe { libc::fcntl(seat_fd, libc::F_DUPFD_CLOEXEC, 3) };
            if dup < 0 {
                return Err(format!("dup drm fd: {}", std::io::Error::last_os_error()));
            }
            let card = Card(unsafe { OwnedFd::from_raw_fd(dup) });
            card.set_client_capability(drm::ClientCapability::UniversalPlanes, true)
                .map_err(|e| format!("universal planes: {e}"))?;
            card.set_client_capability(drm::ClientCapability::Atomic, true)
                .map_err(|e| format!("atomic: {e}"))?;
            let connector = Self::first_connected(&card)?;
            Ok(DrmKms { card, connector })
        }

        fn first_connected(card: &Card) -> Result<connector::Handle, String> {
            let res = card.resource_handles().map_err(|e| e.to_string())?;
            res.connectors()
                .iter()
                .copied()
                .find(|h| {
                    card.get_connector(*h, true)
                        .map(|c| c.state() == connector::State::Connected)
                        .unwrap_or(false)
                })
                .ok_or_else(|| "no connected connector".to_string())
        }

        pub fn connector_id(&self) -> u32 {
            self.connector.into()
        }

        pub fn primary_plane(&self) -> Option<u32> {
            let crtc_index = self.crtc_index()?;
            let planes = self.card.plane_handles().ok()?;
            planes.into_iter().find_map(|plane| {
                let info = self.card.get_plane(plane).ok()?;
                let possible = self
                    .card
                    .resource_handles()
                    .ok()?
                    .filter_crtcs(info.possible_crtcs());
                let crtcs = self.card.resource_handles().ok()?;
                let wanted = crtcs.crtcs().get(crtc_index)?;
                if !possible.contains(wanted) {
                    return None;
                }
                let props = self.card.get_properties(plane).ok()?;
                let is_primary = props.iter().any(|(id, value)| {
                    self.card
                        .get_property(*id)
                        .map(|p| p.name().to_bytes() == b"type" && *value == 1)
                        .unwrap_or(false)
                });
                is_primary.then(|| u32::from(plane))
            })
        }

        fn crtc_index(&self) -> Option<usize> {
            let info = self.card.get_connector(self.connector, false).ok()?;
            let enc = self.card.get_encoder(info.current_encoder()?).ok()?;
            let crtc = enc.crtc()?;
            self.card
                .resource_handles()
                .ok()?
                .crtcs()
                .iter()
                .position(|c| *c == crtc)
        }

        pub fn raw_fd(&self) -> i32 {
            use std::os::fd::AsRawFd;
            self.card.0.as_raw_fd()
        }
    }

    impl KmsIo for DrmKms {
        fn connector_properties(&mut self) -> Result<Vec<PropInfo>, String> {
            let set = self
                .card
                .get_properties(self.connector)
                .map_err(|e| e.to_string())?;
            let (ids, _) = set.as_props_and_values();
            let mut out = Vec::new();
            for id in ids {
                let info = self.card.get_property(*id).map_err(|e| e.to_string())?;
                let enums = match info.value_type() {
                    property::ValueType::Enum(values) => values
                        .values()
                        .1
                        .iter()
                        .map(|e| (e.name().to_string_lossy().into_owned(), e.value()))
                        .collect(),
                    _ => Vec::new(),
                };
                out.push(PropInfo {
                    name: info.name().to_string_lossy().into_owned(),
                    id: u32::from(*id),
                    enums,
                });
            }
            Ok(out)
        }

        fn create_blob(&mut self, bytes: &[u8]) -> Result<u32, String> {
            let v = self
                .card
                .create_property_blob(bytes)
                .map_err(|e| e.to_string())?;
            v.as_blob()
                .map(|b| b as u32)
                .ok_or_else(|| "blob create returned no id".to_string())
        }

        fn destroy_blob(&mut self, id: u32) {
            self.card.destroy_property_blob(id as u64).ok();
        }

        fn commit_connector(&mut self, writes: &[(u32, u64)]) -> Result<(), String> {
            let mut req = AtomicModeReq::new();
            for (prop, value) in writes {
                let handle: property::Handle = drm::control::from_u32(*prop)
                    .ok_or_else(|| format!("bad property id {prop}"))?;
                req.add_raw_property(self.connector.into(), handle, *value);
            }
            self.card
                .atomic_commit(AtomicCommitFlags::ALLOW_MODESET, req)
                .map_err(|e| e.to_string())
        }

        fn current_mode(&mut self) -> Option<OutputMode> {
            let info = self.card.get_connector(self.connector, true).ok()?;
            if info.state() != connector::State::Connected {
                return None;
            }
            let mode = info
                .modes()
                .iter()
                .find(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED))
                .or_else(|| info.modes().first())?;
            let (w, h) = mode.size();
            Some(mode_from_timings(
                w as u32,
                h as u32,
                mode.clock(),
                mode.hsync().2 as u32,
                mode.vsync().2 as u32,
            ))
        }

        fn edid(&mut self) -> Option<Vec<u8>> {
            let set = self.card.get_properties(self.connector).ok()?;
            for (id, value) in set.iter() {
                let info = self.card.get_property(*id).ok()?;
                if info.name().to_bytes() == b"EDID" && *value != 0 {
                    return self.card.get_property_blob(*value).ok();
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::direct_display::{DirectDisplay, FakeHotplug, FakeSeat};
    use crate::display_backend::{DisplayBackend, PresentOutcome};
    use tv_core::colour::ColourInfo;
    use tv_core::hdr::{HdrDecision, HdrLink, SdrReason};

    const PQ: HdrDecision = HdrDecision::Pq {
        link: HdrLink::Rgb10,
    };

    fn display(kms: FakeKms) -> DirectDisplay<FakeSeat, FakeHotplug, KmsDevice<FakeKms>> {
        DirectDisplay::open(
            FakeSeat::default(),
            FakeHotplug::default(),
            KmsDevice::new(kms).unwrap(),
            "/dev/dri/card0",
        )
        .unwrap()
    }

    fn hdr10() -> ColourInfo {
        ColourInfo::from_caps(
            Some("bt2100-pq"),
            Some("34000:16000:13250:34500:7500:3000:15635:16450:10000000:1"),
            Some("1000:400"),
        )
        .unwrap()
    }

    #[test]
    fn timings_give_the_refresh_in_millihertz() {
        let m = mode_from_timings(3840, 2160, 297_000, 4400, 2250);
        assert_eq!(m.refresh_mhz, 30_000);
        assert_eq!(m.pixel_clock_khz, 297_000);
        let m = mode_from_timings(1920, 1080, 148_500, 2200, 1125);
        assert_eq!(m.refresh_mhz, 60_000);
    }

    #[test]
    fn hdr_is_one_atomic_commit_with_bpc_blob_and_colorspace() {
        let mut d = display(FakeKms::vc4_hdmi());
        let c = hdr10();
        let out = d.present(PQ, Some(&c)).unwrap();
        assert!(matches!(out, PresentOutcome::Presented { hdr: true, .. }));
        let io = d.device_mut().kms().io();
        assert_eq!(io.commits.len(), 1);
        assert_eq!(io.commits[0], vec![(33, 10), (32, 200), (31, 9)]);
        assert_eq!(io.blobs.len(), 1);
        assert_eq!(io.blobs[0].1.len(), 32);
        assert_eq!(io.blobs[0].1[4], 2);
    }

    #[test]
    fn unchanged_content_does_not_commit_again() {
        let mut d = display(FakeKms::vc4_hdmi());
        let c = hdr10();
        d.present(PQ, Some(&c)).unwrap();
        d.present(PQ, Some(&c)).unwrap();
        assert_eq!(d.device_mut().kms().io().commits.len(), 1);
    }

    #[test]
    fn back_to_sdr_clears_the_blob_and_frees_the_old_one() {
        let mut d = display(FakeKms::vc4_hdmi());
        let c = hdr10();
        d.present(PQ, Some(&c)).unwrap();
        d.present(HdrDecision::Sdr(SdrReason::ContentIsSdr), None)
            .unwrap();
        let io = d.device_mut().kms().io();
        assert_eq!(io.commits.len(), 2);
        assert_eq!(io.commits[1], vec![(33, 8), (32, 0), (31, 0)]);
        assert_eq!(io.destroyed, vec![200]);
    }

    #[test]
    fn a_refused_commit_falls_back_to_sdr_with_the_reason_and_frees_the_blob() {
        let mut kms = FakeKms::vc4_hdmi();
        kms.fail_commit = true;
        let mut d = display(kms);
        let out = d.present(PQ, Some(&hdr10())).unwrap();
        match out {
            PresentOutcome::HdrFallback { reason, format } => {
                assert!(reason.contains("EINVAL"));
                assert_eq!(format, PixelFormat::Bgra8);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(d.device_mut().kms().io().destroyed, vec![200]);
    }

    #[test]
    fn a_connector_without_hdr_properties_is_an_sdr_fallback_and_writes_nothing() {
        let mut kms = FakeKms::vc4_hdmi();
        kms.properties
            .retain(|p| p.name != "HDR_OUTPUT_METADATA" && p.name != "Colorspace");
        let mut d = display(kms);
        let out = d.present(PQ, Some(&hdr10())).unwrap();
        assert!(matches!(out, PresentOutcome::HdrFallback { .. }));
        assert!(d.device_mut().kms().io().commits.is_empty());
    }

    #[test]
    fn subsampled_link_selects_bt2020_ycc_value_read_from_the_connector() {
        let mut d = display(FakeKms::vc4_hdmi());
        d.present(
            HdrDecision::Pq {
                link: HdrLink::Ycbcr422,
            },
            Some(&hdr10()),
        )
        .unwrap();
        let io = d.device_mut().kms().io();
        assert_eq!(io.commits[0][2], (31, 10));
    }

    #[test]
    fn edid_is_read_from_the_connector_and_parsed_by_the_existing_parser() {
        let mut kms = FakeKms::vc4_hdmi();
        kms.edid = Some(vec![0u8; 128]);
        let mut dev = KmsDevice::new(kms).unwrap();
        assert_eq!(dev.kms().edid().map(|e| e.len()), Some(128));
        assert!(dev.kms().display_capability().is_none());
    }

    #[test]
    fn mode_comes_from_the_connector_and_refreshes_on_hotplug() {
        let mut dev = KmsDevice::new(FakeKms::vc4_hdmi()).unwrap();
        assert_eq!(dev.connected_mode().unwrap().width, 3840);
        dev.kms().io_mut().mode = None;
        assert!(dev.connected_mode().is_some());
        dev.refresh();
        assert!(dev.connected_mode().is_none());
    }
}
