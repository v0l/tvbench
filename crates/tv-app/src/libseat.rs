#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int, c_void};

use crate::direct_display::{Seat, SeatEvent};

#[repr(C)]
pub struct Listener {
    pub enable_seat: extern "C" fn(*mut c_void, *mut c_void),
    pub disable_seat: extern "C" fn(*mut c_void, *mut c_void),
}

#[derive(Clone, Copy)]
pub struct LibseatApi {
    pub open_seat: unsafe extern "C" fn(*const Listener, *mut c_void) -> *mut c_void,
    pub disable_seat: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub close_seat: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub open_device: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_int) -> c_int,
    pub close_device: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    pub get_fd: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub dispatch: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
}

pub struct LoadedLibseat {
    pub api: LibseatApi,
    _lib: libloading::Library,
}

const LIBRARY_NAMES: [&str; 2] = ["libseat.so.1", "libseat.so"];

impl LoadedLibseat {
    pub fn load() -> Result<LoadedLibseat, String> {
        let mut last = String::from("no library name tried");
        for name in LIBRARY_NAMES {
            match unsafe { libloading::Library::new(name) } {
                Ok(lib) => return Self::bind(lib),
                Err(e) => last = format!("{name}: {e}"),
            }
        }
        Err(format!("libseat not found ({last})"))
    }

    fn bind(lib: libloading::Library) -> Result<LoadedLibseat, String> {
        macro_rules! sym {
            ($name:literal) => {
                *unsafe { lib.get(concat!($name, "\0").as_bytes()) }
                    .map_err(|e| format!("libseat symbol {}: {e}", $name))?
            };
        }
        let api = LibseatApi {
            open_seat: sym!("libseat_open_seat"),
            disable_seat: sym!("libseat_disable_seat"),
            close_seat: sym!("libseat_close_seat"),
            open_device: sym!("libseat_open_device"),
            close_device: sym!("libseat_close_device"),
            get_fd: sym!("libseat_get_fd"),
            dispatch: sym!("libseat_dispatch"),
        };
        Ok(LoadedLibseat { api, _lib: lib })
    }
}

#[derive(Default)]
struct Shared {
    events: Vec<SeatEvent>,
}

extern "C" fn on_enable(_seat: *mut c_void, data: *mut c_void) {
    let shared = unsafe { &mut *(data as *mut Shared) };
    shared.events.push(SeatEvent::Enabled);
}

extern "C" fn on_disable(_seat: *mut c_void, data: *mut c_void) {
    let shared = unsafe { &mut *(data as *mut Shared) };
    shared.events.push(SeatEvent::Disabled);
}

static LISTENER: Listener = Listener {
    enable_seat: on_enable,
    disable_seat: on_disable,
};

pub struct LibseatSeat {
    api: LibseatApi,
    handle: *mut c_void,
    shared: Box<Shared>,
    device_id: Option<c_int>,
    device_fd: Option<c_int>,
    _keep: Option<LoadedLibseat>,
}

impl LibseatSeat {
    pub fn open() -> Result<LibseatSeat, String> {
        let loaded = LoadedLibseat::load()?;
        let mut seat = Self::with_api(loaded.api)?;
        seat._keep = Some(loaded);
        Ok(seat)
    }

    pub fn with_api(api: LibseatApi) -> Result<LibseatSeat, String> {
        let mut shared = Box::new(Shared::default());
        let data = &mut *shared as *mut Shared as *mut c_void;
        let handle = unsafe { (api.open_seat)(&LISTENER, data) };
        if handle.is_null() {
            return Err("libseat_open_seat failed, is seatd running".into());
        }
        let mut seat = LibseatSeat {
            api,
            handle,
            shared,
            device_id: None,
            device_fd: None,
            _keep: None,
        };
        seat.dispatch()?;
        Ok(seat)
    }

    fn dispatch(&mut self) -> Result<(), String> {
        let r = unsafe { (self.api.dispatch)(self.handle, 0) };
        if r < 0 {
            return Err("libseat_dispatch failed".into());
        }
        Ok(())
    }

    pub fn device_fd(&self) -> Option<i32> {
        self.device_fd
    }

    pub fn pollable_fd(&self) -> i32 {
        unsafe { (self.api.get_fd)(self.handle) }
    }
}

impl Seat for LibseatSeat {
    fn open_device(&mut self, path: &str) -> Result<(), String> {
        let c = CString::new(path).map_err(|_| "device path has a NUL".to_string())?;
        let mut fd: c_int = -1;
        let id = unsafe { (self.api.open_device)(self.handle, c.as_ptr(), &mut fd) };
        if id < 0 || fd < 0 {
            return Err(format!("seat refused {path}"));
        }
        self.device_id = Some(id);
        self.device_fd = Some(fd);
        Ok(())
    }

    fn poll(&mut self) -> Vec<SeatEvent> {
        if self.dispatch().is_err() {
            return vec![SeatEvent::Disabled];
        }
        let events = std::mem::take(&mut self.shared.events);
        if events.contains(&SeatEvent::Disabled) {
            unsafe { (self.api.disable_seat)(self.handle) };
        }
        events
    }
}

impl Drop for LibseatSeat {
    fn drop(&mut self) {
        unsafe {
            if let Some(id) = self.device_id.take() {
                (self.api.close_device)(self.handle, id);
            }
            (self.api.close_seat)(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        listener: Option<*const Listener>,
        data: Option<*mut c_void>,
        pending: Vec<bool>,
        calls: Vec<String>,
        refuse_open: bool,
    }

    thread_local! {
        static FAKE: RefCell<Fake> = RefCell::new(Fake::default());
    }

    unsafe extern "C" fn open_seat(l: *const Listener, d: *mut c_void) -> *mut c_void {
        FAKE.with(|f| {
            let mut f = f.borrow_mut();
            f.listener = Some(l);
            f.data = Some(d);
            f.calls.push("open_seat".into());
            f.pending.push(true);
        });
        0x10 as *mut c_void
    }

    unsafe extern "C" fn disable_seat(_: *mut c_void) -> c_int {
        FAKE.with(|f| f.borrow_mut().calls.push("disable_seat".into()));
        0
    }

    unsafe extern "C" fn close_seat(_: *mut c_void) -> c_int {
        FAKE.with(|f| f.borrow_mut().calls.push("close_seat".into()));
        0
    }

    unsafe extern "C" fn open_device(_: *mut c_void, p: *const c_char, fd: *mut c_int) -> c_int {
        FAKE.with(|f| {
            let mut f = f.borrow_mut();
            let path = unsafe { std::ffi::CStr::from_ptr(p) }
                .to_string_lossy()
                .into_owned();
            f.calls.push(format!("open_device {path}"));
            if f.refuse_open {
                return -1;
            }
            unsafe { *fd = 77 };
            5
        })
    }

    unsafe extern "C" fn close_device(_: *mut c_void, id: c_int) -> c_int {
        FAKE.with(|f| f.borrow_mut().calls.push(format!("close_device {id}")));
        0
    }

    unsafe extern "C" fn get_fd(_: *mut c_void) -> c_int {
        99
    }

    unsafe extern "C" fn dispatch(_: *mut c_void, _: c_int) -> c_int {
        let (pending, listener, data) = FAKE.with(|f| {
            let mut f = f.borrow_mut();
            (
                std::mem::take(&mut f.pending),
                f.listener.unwrap(),
                f.data.unwrap(),
            )
        });
        for enable in pending {
            let l = unsafe { &*listener };
            if enable {
                (l.enable_seat)(0x10 as *mut c_void, data);
            } else {
                (l.disable_seat)(0x10 as *mut c_void, data);
            }
        }
        0
    }

    fn api() -> LibseatApi {
        FAKE.with(|f| *f.borrow_mut() = Fake::default());
        LibseatApi {
            open_seat,
            disable_seat,
            close_seat,
            open_device,
            close_device,
            get_fd,
            dispatch,
        }
    }

    fn queue(enable: bool) {
        FAKE.with(|f| f.borrow_mut().pending.push(enable));
    }

    fn calls() -> Vec<String> {
        FAKE.with(|f| f.borrow().calls.clone())
    }

    #[test]
    fn initial_enable_is_delivered_as_enabled() {
        let mut seat = LibseatSeat::with_api(api()).unwrap();
        assert_eq!(seat.poll(), vec![SeatEvent::Enabled]);
        assert_eq!(seat.poll(), vec![]);
    }

    #[test]
    fn vt_switch_callbacks_map_to_events_and_disable_is_acknowledged() {
        let mut seat = LibseatSeat::with_api(api()).unwrap();
        seat.poll();
        queue(false);
        assert_eq!(seat.poll(), vec![SeatEvent::Disabled]);
        assert!(calls().contains(&"disable_seat".to_string()));
        queue(true);
        assert_eq!(seat.poll(), vec![SeatEvent::Enabled]);
        assert_eq!(calls().iter().filter(|c| *c == "disable_seat").count(), 1);
    }

    #[test]
    fn device_is_opened_through_the_seat_and_closed_on_drop() {
        let mut seat = LibseatSeat::with_api(api()).unwrap();
        seat.open_device("/dev/dri/card0").unwrap();
        assert_eq!(seat.device_fd(), Some(77));
        assert_eq!(seat.pollable_fd(), 99);
        drop(seat);
        let c = calls();
        assert!(c.contains(&"open_device /dev/dri/card0".to_string()));
        let close_device = c.iter().position(|x| x == "close_device 5").unwrap();
        let close_seat = c.iter().position(|x| x == "close_seat").unwrap();
        assert!(close_device < close_seat);
    }

    #[test]
    fn refused_device_is_an_error() {
        let mut seat = LibseatSeat::with_api(api()).unwrap();
        FAKE.with(|f| f.borrow_mut().refuse_open = true);
        assert!(seat.open_device("/dev/dri/card0").is_err());
        assert_eq!(seat.device_fd(), None);
    }

    #[test]
    fn seat_that_will_not_open_is_an_error() {
        unsafe extern "C" fn none(_: *const Listener, _: *mut c_void) -> *mut c_void {
            std::ptr::null_mut()
        }
        let mut a = api();
        a.open_seat = none;
        assert!(LibseatSeat::with_api(a).is_err());
    }

    #[test]
    fn library_missing_reports_an_error_not_a_panic() {
        let r = LoadedLibseat::bind(unsafe { libloading::Library::new("libc.so.6") }.unwrap());
        assert!(r.is_err());
    }
}
