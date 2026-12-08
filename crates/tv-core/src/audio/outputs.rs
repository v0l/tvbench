use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::eld::Eld;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Hdmi,
    Analog,
    Usb,
    Bluetooth,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub alsa_device: String,
    pub connected: Option<bool>,
    pub eld: Option<Eld>,
}

impl Output {
    pub fn is_usable(&self) -> bool {
        self.connected != Some(false)
    }

    pub fn detail(&self) -> String {
        match (self.kind, self.connected) {
            (Kind::Hdmi, Some(false)) => "not connected".into(),
            (Kind::Hdmi, Some(true)) => match &self.eld {
                Some(e) if !e.monitor_name.is_empty() => e.monitor_name.clone(),
                _ => "connected".into(),
            },
            (Kind::Hdmi, None) => "connection unknown".into(),
            _ => String::new(),
        }
    }
}

pub trait AudioOutputs: Send + Sync {
    fn list(&self) -> Vec<Output>;
}

#[derive(Default)]
pub struct FakeOutputs {
    outputs: Mutex<Vec<Output>>,
}

impl FakeOutputs {
    pub fn new(outputs: Vec<Output>) -> FakeOutputs {
        FakeOutputs {
            outputs: Mutex::new(outputs),
        }
    }

    pub fn set(&self, outputs: Vec<Output>) {
        *self.outputs.lock().unwrap() = outputs;
    }
}

impl AudioOutputs for FakeOutputs {
    fn list(&self) -> Vec<Output> {
        self.outputs.lock().unwrap().clone()
    }
}

pub struct ProcOutputs {
    root: PathBuf,
}

impl ProcOutputs {
    pub fn new(root: impl Into<PathBuf>) -> ProcOutputs {
        ProcOutputs { root: root.into() }
    }

    pub fn system() -> ProcOutputs {
        ProcOutputs::new("/proc/asound")
    }
}

impl AudioOutputs for ProcOutputs {
    fn list(&self) -> Vec<Output> {
        scan(&self.root)
    }
}

struct Card {
    number: u32,
    id: String,
    driver: String,
    long_name: String,
}

fn parse_cards(text: &str) -> Vec<Card> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((head, tail)) = line.split_once(':') else {
            continue;
        };
        let Some((num, rest)) = head.trim().split_once('[') else {
            continue;
        };
        let Ok(number) = num.trim().parse::<u32>() else {
            continue;
        };
        let id = rest.trim_end_matches(']').trim().to_string();
        let (driver, long_name) = match tail.split_once(" - ") {
            Some((d, l)) => (d.trim().to_string(), l.trim().to_string()),
            None => (tail.trim().to_string(), String::new()),
        };
        out.push(Card {
            number,
            id,
            driver,
            long_name,
        });
    }
    out
}

fn playback_devices(card_dir: &Path) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(card_dir) else {
        return out;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(num) = name
            .strip_prefix("pcm")
            .and_then(|n| n.strip_suffix('p'))
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let info = fs::read_to_string(e.path().join("info")).unwrap_or_default();
        let pcm_name = info
            .lines()
            .find_map(|l| l.strip_prefix("name:"))
            .map(|n| n.trim().to_string())
            .unwrap_or_default();
        out.push((num, pcm_name));
    }
    out.sort();
    out
}

fn eld_files(card_dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(card_dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("eld#"))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn kind_of(card: &Card, pcm_name: &str) -> Kind {
    let id = card.id.to_lowercase();
    let driver = card.driver.to_lowercase();
    if id.contains("hdmi") || driver.contains("hdmi") || pcm_name.to_lowercase().contains("hdmi") {
        Kind::Hdmi
    } else if id.contains("blue") || driver.contains("blue") {
        Kind::Bluetooth
    } else if driver.contains("usb") {
        Kind::Usb
    } else {
        Kind::Analog
    }
}

fn scan(root: &Path) -> Vec<Output> {
    let cards_text = fs::read_to_string(root.join("cards")).unwrap_or_default();
    let mut cards = parse_cards(&cards_text);
    cards.sort_by(|a, b| a.id.cmp(&b.id).then(a.number.cmp(&b.number)));
    let mut out: Vec<Output> = Vec::new();
    for card in &cards {
        let dir = root.join(format!("card{}", card.number));
        let devices = playback_devices(&dir);
        let elds = eld_files(&dir);
        let mut hdmi_index = 0;
        for (num, pcm_name) in devices {
            let kind = kind_of(card, &pcm_name);
            let (connected, eld) = if kind == Kind::Hdmi {
                let text = elds
                    .get(hdmi_index)
                    .and_then(|p| fs::read_to_string(p).ok());
                hdmi_index += 1;
                match text {
                    Some(t) => (super::eld::proc_monitor_present(&t), Eld::parse_proc(&t)),
                    None => (None, None),
                }
            } else {
                (None, None)
            };
            out.push(Output {
                id: format!("{}:{}", card.id, num),
                name: String::new(),
                kind,
                alsa_device: format!("hw:CARD={},DEV={}", card.id, num),
                connected,
                eld,
            });
            let last = out.len() - 1;
            out[last].name = card_name(card, kind, &pcm_name);
        }
    }
    name_in_order(&mut out);
    out
}

fn card_name(card: &Card, kind: Kind, _pcm_name: &str) -> String {
    match kind {
        Kind::Hdmi => "HDMI".into(),
        Kind::Usb => "USB audio".into(),
        Kind::Bluetooth => "Bluetooth".into(),
        Kind::Analog => {
            let l = format!("{} {}", card.id, card.long_name).to_lowercase();
            if l.contains("headphone") {
                "Headphones".into()
            } else if card.long_name.is_empty() {
                card.id.clone()
            } else {
                card.long_name.clone()
            }
        }
    }
}

fn name_in_order(list: &mut [Output]) {
    let usb = list.iter().filter(|o| o.kind == Kind::Usb).count();
    let mut h = 0;
    let mut u = 0;
    for o in list.iter_mut() {
        match o.kind {
            Kind::Hdmi => {
                h += 1;
                o.name = format!("HDMI {h}");
            }
            Kind::Usb if usb > 1 => {
                u += 1;
                o.name = format!("USB audio {u}");
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn pcm(root: &Path, card: u32, dev: u32, name: &str) {
        write(
            root,
            &format!("card{card}/pcm{dev}p/info"),
            &format!(
                "card: {card}\ndevice: {dev}\nsubdevice: 0\nid: {name}\nname: {name}\nsubname: subdevice #0\n"
            ),
        );
    }

    fn eld(connected: bool, name: &str) -> String {
        if !connected {
            return "monitor_present\t\t0\neld_valid\t\t0\n".into();
        }
        format!(
            "monitor_present\t\t1\neld_valid\t\t1\nmonitor_name\t\t{name}\nspeakers\t\t[0x0f] FL/FR LFE FC\nsad_count\t\t2\nsad0_coding_type\t[0x1] LPCM\nsad0_channels\t\t2\nsad0_rates\t\t[0x60] 44100 48000\nsad1_coding_type\t[0x2] AC-3\nsad1_channels\t\t6\nsad1_rates\t\t[0x40] 48000\n"
        )
    }

    fn pi5(root: &Path, second_connected: bool) {
        write(
            root,
            "cards",
            " 0 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0\n                      vc4-hdmi-0\n 1 [vc4hdmi1       ]: vc4-hdmi - vc4-hdmi-1\n                      vc4-hdmi-1\n 2 [Device         ]: USB-Audio - USB Audio Device\n                      Generic USB Audio Device at usb-xhci-hcd.0-1\n",
        );
        pcm(root, 0, 0, "MAI PCM i2s-hifi-0");
        pcm(root, 1, 0, "MAI PCM i2s-hifi-0");
        pcm(root, 2, 0, "USB Audio");
        write(root, "card0/eld#0.0", &eld(true, "LG TV"));
        write(root, "card1/eld#0.0", &eld(second_connected, "Denon"));
    }

    #[test]
    fn a_pi_5_with_two_hdmi_ports_and_a_usb_dac() {
        let dir = tempfile::tempdir().unwrap();
        pi5(dir.path(), true);
        let list = ProcOutputs::new(dir.path()).list();
        let ids: Vec<_> = list.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["Device:0", "vc4hdmi0:0", "vc4hdmi1:0"]);
        let names: Vec<_> = list.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["USB audio", "HDMI 1", "HDMI 2"]);
        assert_eq!(list[0].kind, Kind::Usb);
        assert_eq!(list[1].kind, Kind::Hdmi);
        assert_eq!(list[1].alsa_device, "hw:CARD=vc4hdmi0,DEV=0");
        assert_eq!(list[1].connected, Some(true));
        assert_eq!(list[1].detail(), "LG TV");
        assert_eq!(list[2].detail(), "Denon");
        assert_eq!(
            list[1].eld.as_ref().unwrap().accepts_summary(),
            "PCM up to 2 channels, Dolby Digital"
        );
        assert_eq!(list[0].connected, None);
    }

    #[test]
    fn ids_do_not_change_when_the_card_numbers_swap() {
        let a = tempfile::tempdir().unwrap();
        pi5(a.path(), true);
        let b = tempfile::tempdir().unwrap();
        write(
            b.path(),
            "cards",
            " 0 [Device         ]: USB-Audio - USB Audio Device\n 1 [vc4hdmi1       ]: vc4-hdmi - vc4-hdmi-1\n 2 [vc4hdmi0       ]: vc4-hdmi - vc4-hdmi-0\n",
        );
        pcm(b.path(), 0, 0, "USB Audio");
        pcm(b.path(), 1, 0, "MAI PCM i2s-hifi-0");
        pcm(b.path(), 2, 0, "MAI PCM i2s-hifi-0");
        write(b.path(), "card1/eld#0.0", &eld(true, "Denon"));
        write(b.path(), "card2/eld#0.0", &eld(true, "LG TV"));
        let la = ProcOutputs::new(a.path()).list();
        let lb = ProcOutputs::new(b.path()).list();
        let ia: Vec<_> = la.iter().map(|o| (&o.id, &o.name, o.detail())).collect();
        let ib: Vec<_> = lb.iter().map(|o| (&o.id, &o.name, o.detail())).collect();
        assert_eq!(ia, ib);
    }

    #[test]
    fn an_unplugged_hdmi_port_is_listed_as_not_connected() {
        let dir = tempfile::tempdir().unwrap();
        pi5(dir.path(), false);
        let list = ProcOutputs::new(dir.path()).list();
        let second = list.iter().find(|o| o.name == "HDMI 2").unwrap();
        assert_eq!(second.connected, Some(false));
        assert_eq!(second.detail(), "not connected");
        assert!(!second.is_usable());
        assert!(second.eld.is_none());
    }

    #[test]
    fn a_desktop_with_analog_and_hda_hdmi_on_one_card() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "cards",
            " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0xf7210000 irq 130\n",
        );
        pcm(dir.path(), 0, 0, "ALC892 Analog");
        pcm(dir.path(), 0, 3, "HDMI 0");
        pcm(dir.path(), 0, 7, "HDMI 1");
        write(dir.path(), "card0/eld#2.0", &eld(true, "Dell U2720"));
        write(dir.path(), "card0/eld#2.1", &eld(false, ""));
        let list = ProcOutputs::new(dir.path()).list();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].kind, Kind::Analog);
        assert_eq!(list[0].name, "HDA Intel PCH");
        assert_eq!(list[1].name, "HDMI 1");
        assert_eq!(list[1].id, "PCH:3");
        assert_eq!(list[1].detail(), "Dell U2720");
        assert_eq!(list[2].name, "HDMI 2");
        assert_eq!(list[2].connected, Some(false));
    }

    #[test]
    fn a_headphone_card_and_a_missing_tree() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "cards",
            " 0 [Headphones     ]: bcm2835_headphones - bcm2835 Headphones\n",
        );
        pcm(dir.path(), 0, 0, "bcm2835 Headphones");
        let list = ProcOutputs::new(dir.path()).list();
        assert_eq!(list[0].name, "Headphones");
        assert_eq!(list[0].kind, Kind::Analog);
        assert!(ProcOutputs::new(dir.path().join("none")).list().is_empty());
    }

    #[test]
    fn a_card_without_a_playback_device_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "cards",
            " 0 [Mic            ]: USB-Audio - USB Mic\n",
        );
        write(dir.path(), "card0/pcm0c/info", "name: capture\n");
        assert!(ProcOutputs::new(dir.path()).list().is_empty());
    }
}
