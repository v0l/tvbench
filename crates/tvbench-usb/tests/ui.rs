use egui::Vec2;
use egui_kittest::Harness;
use std::cell::RefCell;
use std::rc::Rc;
use tvbench_flash::device::Policy;
use tvbench_usb::devices::candidates_from_json;
use tvbench_usb::ui::{Maker, SourceKind};

const LISTING: &str = r#"{"blockdevices":[
{"name":"sda","path":"/dev/sda","size":2000398934016,"type":"disk","rm":false,"ro":false,"tran":"sata","model":"Data Disk","fstype":null,"label":null,"mountpoints":[null],
 "children":[{"name":"sda1","path":"/dev/sda1","size":2000000000000,"type":"part","rm":false,"ro":false,"tran":null,"model":null,"fstype":"ext4","label":null,"mountpoints":["/"]}]},
{"name":"sdh","path":"/dev/sdh","size":31914983424,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"SD Reader","fstype":null,"label":null,"mountpoints":[null]},
{"name":"sdb","path":"/dev/sdb","size":15376000000,"type":"disk","rm":true,"ro":false,"tran":"usb","model":"Cruzer","fstype":null,"label":null,"mountpoints":[null]}
]}"#;

fn maker() -> Maker {
    let mut maker = Maker::new(std::env::temp_dir());
    maker.set_devices(candidates_from_json(LISTING, &Policy::default()).unwrap());
    maker
}

fn harness(width: f32, height: f32, maker: Rc<RefCell<Maker>>) -> Harness<'static> {
    Harness::builder()
        .with_size(Vec2::new(width, height))
        .build_ui(move |ui| {
            egui_bench::install(ui.ctx());
            maker.borrow_mut().show(ui);
        })
}

#[test]
fn refused_disk_cannot_be_picked_and_write_needs_a_target() {
    let maker = Rc::new(RefCell::new(maker()));
    let mut h = harness(1000.0, 700.0, maker.clone());
    h.run();
    assert!(!maker.borrow().ready());
    maker.borrow_mut().selected = Some(2);
    let mut again = maker.borrow().devices.clone();
    assert!(!again.pop().unwrap().allowed());
    maker.borrow_mut().set_devices(again.clone());
    assert!(maker.borrow().target().is_none());
    maker.borrow_mut().selected = Some(0);
    assert!(maker.borrow().ready());
}

#[test]
fn file_source_needs_a_path() {
    let m = Rc::new(RefCell::new(maker()));
    m.borrow_mut().selected = Some(0);
    m.borrow_mut().source_kind = SourceKind::File;
    assert!(!m.borrow().ready());
    m.borrow_mut().image_path = "/tmp/tvbench-pi5.img".to_string();
    assert!(m.borrow().ready());
}

#[test]
fn screen_fits_desktop_and_phone_widths() {
    for (name, w, h) in [("desktop", 1000.0, 700.0), ("phone", 390.0, 844.0)] {
        let m = Rc::new(RefCell::new(maker()));
        m.borrow_mut().selected = Some(0);
        let mut harness = harness(w, h, m.clone());
        harness.run();
        let right = harness.ctx.globally_used_rect().right();
        assert!(right <= w + 0.5, "{name}: content reaches {right} of {w}");
        let image = harness.render().unwrap();
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../target/shots/usb_maker_{name}.png"));
        if std::env::var("TVBENCH_SAVE_SHOTS").is_ok() {
            std::fs::create_dir_all(out.parent().unwrap()).unwrap();
            image.save(out).unwrap();
        }
    }
}

#[test]
fn confirm_modal_fits_a_phone() {
    let m = Rc::new(RefCell::new(maker()));
    m.borrow_mut().selected = Some(0);
    m.borrow_mut().confirming = true;
    let mut harness = harness(390.0, 844.0, m.clone());
    harness.run();
    assert!(m.borrow().confirming);
    let image = harness.render().unwrap();
    if std::env::var("TVBENCH_SAVE_SHOTS").is_ok() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/shots/usb_maker_confirm_phone.png");
        std::fs::create_dir_all(out.parent().unwrap()).unwrap();
        image.save(out).unwrap();
    }
}
