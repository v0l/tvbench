use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::cell::RefCell;
use std::rc::Rc;
use tvbench_flash::device::Policy;
use tvbench_usb::devices::candidates_from_json;
use tvbench_usb::ui::{Maker, SourceKind};

const HAZARDS: &str = r#"{"blockdevices":[
{"name":"sdc","path":"/dev/sdc","size":16000000000,"type":"disk","rm":false,"ro":false,"tran":"usb","model":"Fixed","fstype":null,"label":null,"mountpoints":[null]},
{"name":"nvme0n1","path":"/dev/nvme0n1","size":16000000000,"type":"disk","rm":true,"ro":false,"tran":"nvme","model":"Fast","fstype":null,"label":null,"mountpoints":[null]},
{"name":"sdd","path":"/dev/sdd","size":16000000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Pool","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"sdd1","path":"/dev/sdd1","size":15000000000,"type":"part","rm":true,"ro":false,"tran":null,"model":null,"fstype":"zfs_member","label":null,"mountpoints":[null]}]},
{"name":"sde","path":"/dev/sde","size":16000000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Boot","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"sde1","path":"/dev/sde1","size":15000000000,"type":"part","rm":true,"ro":false,"tran":null,"model":null,"fstype":"ext4","label":null,"mountpoints":["/boot"]}]},
{"name":"sdf","path":"/dev/sdf","size":16000000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Stick","fstype":null,"label":null,"mountpoints":[null]}
]}"#;

fn maker() -> Maker {
    let mut m = Maker::new(std::env::temp_dir());
    m.set_devices(candidates_from_json(HAZARDS, &Policy::default()).unwrap());
    m
}

fn stick_index(m: &Maker) -> usize {
    m.devices.iter().position(|c| c.path == "/dev/sdf").unwrap()
}

#[test]
fn panel_never_offers_fixed_nvme_zfs_or_system_disks() {
    let mut m = maker();
    for index in 0..m.devices.len() {
        m.selected = Some(index);
        let path = m.devices[index].path.clone();
        if path == "/dev/sdf" {
            assert_eq!(m.target().map(|c| c.path.as_str()), Some("/dev/sdf"));
        } else {
            assert!(!m.devices[index].allowed(), "{path} must be refused");
            assert!(m.target().is_none(), "{path} must not be a target");
        }
    }
    assert_eq!(m.devices.iter().filter(|c| c.allowed()).count(), 1);
}

#[test]
fn erase_needs_the_device_name_typed() {
    let mut m = maker();
    m.selected = Some(stick_index(&m));
    m.source_kind = SourceKind::File;
    m.image_path = "/nonexistent/tvbench.img".to_string();
    m.confirming = true;
    assert!(m.begin().is_none());
    for wrong in ["", "sdf", "/dev/sde", "/dev/sdf1"] {
        m.confirm_text = wrong.to_string();
        assert!(!m.confirm_matches(), "{wrong:?}");
        assert!(m.begin().is_none(), "{wrong:?}");
    }
    m.confirm_text = "/dev/sdf".to_string();
    assert!(m.confirm_matches());
    m.begin()
        .expect("typed name starts the job")
        .join()
        .unwrap();
    assert!(!m.confirming);
    assert!(m.confirm_text.is_empty());
}

#[test]
fn erase_button_stays_dead_until_the_name_matches() {
    let mut inner = maker();
    inner.selected = Some(stick_index(&inner));
    inner.source_kind = SourceKind::File;
    inner.image_path = "/nonexistent/tvbench.img".to_string();
    inner.confirming = true;
    let m = Rc::new(RefCell::new(inner));
    let shared = m.clone();
    let mut h = Harness::builder()
        .with_size(Vec2::new(390.0, 844.0))
        .build_ui(move |ui| {
            egui_bench::install(ui.ctx());
            shared.borrow_mut().show(ui);
        });
    h.run();
    h.get_by_label("erase and write").click();
    h.run();
    assert!(m.borrow().confirming);
    m.borrow_mut().confirm_text = "/dev/sdf".to_string();
    h.run();
    h.get_by_label("erase and write").click();
    h.run_steps(4);
    assert!(!m.borrow().confirming);
}
