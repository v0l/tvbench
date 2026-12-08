use std::io::Write;
use std::os::fd::AsFd;
use std::time::Duration;

use anyhow::{Context, Result};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};

const KEYMAP: &str = "xkb_keymap {
  xkb_keycodes { include \"evdev+aliases(qwerty)\" };
  xkb_types { include \"complete\" };
  xkb_compat { include \"complete\" };
  xkb_symbols { include \"pc+us\" };
  xkb_geometry { include \"pc(pc105)\" };
};";

struct State {
    seat: Option<wl_seat::WlSeat>,
    manager: Option<ZwpVirtualKeyboardManagerV1>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_seat" => state.seat = Some(registry.bind(name, version.min(5), qh, ())),
                "zwp_virtual_keyboard_manager_v1" => {
                    state.manager = Some(registry.bind(name, 1, qh, ()))
                }
                _ => {}
            }
        }
    }
}

delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(State: ignore ZwpVirtualKeyboardV1);

fn keycode(name: &str) -> Option<u32> {
    Some(match name {
        "up" => 103,
        "down" => 108,
        "left" => 105,
        "right" => 106,
        "enter" => 28,
        "esc" => 1,
        "backspace" => 14,
        "dot" => 52,
        "slash" => 53,
        "colon" => 39,
        s if s.len() == 1 => {
            let c = s.chars().next()?;
            match c {
                'a'..='z' => [
                    30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20,
                    22, 47, 17, 45, 21, 44,
                ][(c as u8 - b'a') as usize],
                ' ' => 57,
                '1'..='9' => 2 + (c as u8 - b'1') as u32,
                '0' => 11,
                _ => return None,
            }
        }
        _ => return None,
    })
}

pub fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let gap = Duration::from_millis(
        std::env::var("VKBD_GAP_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(120),
    );
    let conn = Connection::connect_to_env().context("no wayland display")?;
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let _registry = conn.display().get_registry(&qh, ());
    let mut state = State {
        seat: None,
        manager: None,
    };
    queue.roundtrip(&mut state)?;
    let seat = state.seat.clone().context("no seat")?;
    let manager = state
        .manager
        .clone()
        .context("no virtual keyboard manager")?;
    let kb = manager.create_virtual_keyboard(&seat, &qh, ());

    let name = std::ffi::CString::new("vkbd")?;
    let fd = rustix::fs::memfd_create(&name, rustix::fs::MemfdFlags::CLOEXEC)?;
    let mut file = std::fs::File::from(fd);
    let mut bytes = KEYMAP.as_bytes().to_vec();
    bytes.push(0);
    file.write_all(&bytes)?;
    kb.keymap(1, file.as_fd(), bytes.len() as u32);
    queue.roundtrip(&mut state)?;

    let start = std::time::Instant::now();
    let t = |s: &std::time::Instant| s.elapsed().as_millis() as u32;
    std::thread::sleep(Duration::from_millis(400));
    queue.roundtrip(&mut state)?;
    kb.modifiers(0, 0, 0, 0);
    queue.roundtrip(&mut state)?;
    std::thread::sleep(Duration::from_millis(300));
    for a in &args {
        if let Some(ms) = a.strip_prefix("wait:") {
            std::thread::sleep(Duration::from_millis(ms.parse()?));
            continue;
        }
        let ctrl = a.strip_prefix("ctrl+");
        let code = keycode(ctrl.unwrap_or(a)).with_context(|| format!("unknown key {a}"))?;
        let shifted = a == "colon";
        if ctrl.is_some() {
            kb.modifiers(4, 0, 0, 0);
            queue.roundtrip(&mut state)?;
        }
        if shifted {
            kb.modifiers(1, 0, 0, 0);
            queue.roundtrip(&mut state)?;
        }
        kb.key(t(&start), code, 1);
        queue.roundtrip(&mut state)?;
        std::thread::sleep(Duration::from_millis(40));
        kb.key(t(&start), code, 0);
        queue.roundtrip(&mut state)?;
        if shifted || ctrl.is_some() {
            kb.modifiers(0, 0, 0, 0);
            queue.roundtrip(&mut state)?;
        }
        std::thread::sleep(gap);
    }
    queue.roundtrip(&mut state)?;
    Ok(())
}
