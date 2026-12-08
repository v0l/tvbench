use crate::direct_display::{Hotplug, HotplugEvent};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uevent {
    pub action: String,
    pub devpath: String,
    pub vars: Vec<(String, String)>,
}

impl Uevent {
    pub fn var(&self, key: &str) -> Option<&str> {
        self.vars
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn is_drm_hotplug(&self) -> bool {
        self.action == "change"
            && self.var("SUBSYSTEM") == Some("drm")
            && self.var("HOTPLUG") == Some("1")
    }
}

pub fn parse_uevent(bytes: &[u8]) -> Option<Uevent> {
    let mut parts = bytes.split(|b| *b == 0).filter(|p| !p.is_empty());
    let header = std::str::from_utf8(parts.next()?).ok()?;
    let (action, devpath) = header.split_once('@')?;
    let vars = parts
        .filter_map(|p| {
            let s = std::str::from_utf8(p).ok()?;
            let (k, v) = s.split_once('=')?;
            Some((k.to_string(), v.to_string()))
        })
        .collect();
    Some(Uevent {
        action: action.to_string(),
        devpath: devpath.to_string(),
        vars,
    })
}

pub trait UeventSource {
    fn recv(&mut self) -> Option<Vec<u8>>;
}

pub struct UdevHotplug<S> {
    source: S,
}

impl<S: UeventSource> UdevHotplug<S> {
    pub fn new(source: S) -> UdevHotplug<S> {
        UdevHotplug { source }
    }
}

impl<S: UeventSource> Hotplug for UdevHotplug<S> {
    fn poll(&mut self) -> Vec<HotplugEvent> {
        let mut out = Vec::new();
        while let Some(raw) = self.source.recv() {
            if parse_uevent(&raw).is_some_and(|e| e.is_drm_hotplug()) {
                out.push(HotplugEvent::ConnectorChanged);
            }
        }
        out
    }
}

#[derive(Default)]
pub struct FakeUeventSource {
    pub queued: std::collections::VecDeque<Vec<u8>>,
}

impl UeventSource for FakeUeventSource {
    fn recv(&mut self) -> Option<Vec<u8>> {
        self.queued.pop_front()
    }
}

#[cfg(target_os = "linux")]
pub mod netlink {
    #![allow(unsafe_code)]

    use super::UeventSource;

    const KERNEL_GROUP: u32 = 1;

    pub struct NetlinkUevents {
        fd: i32,
    }

    impl NetlinkUevents {
        pub fn open() -> Result<NetlinkUevents, String> {
            let fd = unsafe {
                libc::socket(
                    libc::AF_NETLINK,
                    libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
                    libc::NETLINK_KOBJECT_UEVENT,
                )
            };
            if fd < 0 {
                return Err(format!(
                    "netlink socket: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
            addr.nl_family = libc::AF_NETLINK as libc::sa_family_t;
            addr.nl_groups = KERNEL_GROUP;
            let r = unsafe {
                libc::bind(
                    fd,
                    &addr as *const libc::sockaddr_nl as *const libc::sockaddr,
                    std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
                )
            };
            if r < 0 {
                let e = std::io::Error::last_os_error();
                unsafe { libc::close(fd) };
                return Err(format!("netlink bind: {e}"));
            }
            Ok(NetlinkUevents { fd })
        }

        pub fn pollable_fd(&self) -> i32 {
            self.fd
        }
    }

    impl UeventSource for NetlinkUevents {
        fn recv(&mut self) -> Option<Vec<u8>> {
            let mut buf = vec![0u8; 8192];
            let n = unsafe { libc::recv(self.fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n <= 0 {
                return None;
            }
            buf.truncate(n as usize);
            Some(buf)
        }
    }

    impl Drop for NetlinkUevents {
        fn drop(&mut self) {
            unsafe { libc::close(self.fd) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn recorded_connector_change() -> Vec<u8> {
        let mut v = Vec::new();
        for part in [
            "change@/devices/platform/gpu/drm/card0",
            "ACTION=change",
            "DEVPATH=/devices/platform/gpu/drm/card0",
            "SUBSYSTEM=drm",
            "HOTPLUG=1",
            "CONNECTOR=33",
            "DEVNAME=/dev/dri/card0",
            "DEVTYPE=drm_minor",
            "SEQNUM=4412",
        ] {
            v.extend_from_slice(part.as_bytes());
            v.push(0);
        }
        v
    }

    fn other(subsystem: &str, action: &str) -> Vec<u8> {
        format!("{action}@/devices/x\0ACTION={action}\0SUBSYSTEM={subsystem}\0SEQNUM=1\0")
            .into_bytes()
    }

    #[test]
    fn recorded_bytes_parse_to_a_drm_hotplug() {
        let e = parse_uevent(&recorded_connector_change()).unwrap();
        assert_eq!(e.action, "change");
        assert_eq!(e.devpath, "/devices/platform/gpu/drm/card0");
        assert_eq!(e.var("CONNECTOR"), Some("33"));
        assert!(e.is_drm_hotplug());
    }

    #[test]
    fn garbage_does_not_parse() {
        assert!(parse_uevent(b"").is_none());
        assert!(parse_uevent(b"no at sign\0A=b\0").is_none());
        assert!(parse_uevent(&[0xff, 0xfe, 0]).is_none());
    }

    #[test]
    fn only_drm_change_with_hotplug_flag_maps_to_an_event() {
        let mut src = FakeUeventSource::default();
        src.queued.push_back(other("usb", "change"));
        src.queued.push_back(other("drm", "add"));
        src.queued.push_back(other("drm", "change"));
        src.queued.push_back(recorded_connector_change());
        src.queued.push_back(recorded_connector_change());
        let mut hp = UdevHotplug::new(src);
        assert_eq!(
            hp.poll(),
            vec![
                HotplugEvent::ConnectorChanged,
                HotplugEvent::ConnectorChanged
            ]
        );
        assert!(hp.poll().is_empty());
    }

    #[test]
    fn hotplug_event_rewrites_the_link_through_direct_display() {
        use crate::direct_display::{DirectDisplay, FakeDevice, FakeSeat};
        use crate::display_backend::DisplayBackend;
        use tv_core::hdr::{HdrDecision, HdrLink};
        let mut src = FakeUeventSource::default();
        src.queued.push_back(recorded_connector_change());
        let mut d = DirectDisplay::open(
            FakeSeat::default(),
            UdevHotplug::new(src),
            FakeDevice::vc4_hdmi_4k30(),
            "/dev/dri/card0",
        )
        .unwrap();
        d.device_mut().mode = None;
        let out = d
            .present(
                HdrDecision::Pq {
                    link: HdrLink::Rgb10,
                },
                None,
            )
            .unwrap();
        assert_eq!(out, crate::display_backend::PresentOutcome::NoDisplay);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn netlink_socket_opens_and_reads_nothing_when_quiet() {
        let mut s = netlink::NetlinkUevents::open().unwrap();
        let _ = s.pollable_fd();
        let _ = s.recv();
    }
}
