#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;

use libloading::Library;

#[repr(C, align(8))]
struct WmInfo {
    version: [u8; 3],
    subsystem: i32,
    display: *mut c_void,
    surface: *mut c_void,
    rest: [usize; 28],
}

type Display = *mut c_void;
type Config = *mut c_void;

const ATTRS: &[(&str, c_int)] = &[
    ("CONFIG_ID", 0x3028),
    ("BUFFER_SIZE", 0x3020),
    ("RED", 0x3024),
    ("GREEN", 0x3023),
    ("BLUE", 0x3022),
    ("ALPHA", 0x3021),
    ("DEPTH", 0x3025),
    ("STENCIL", 0x3026),
    ("SAMPLES", 0x3031),
    ("SAMPLE_BUFFERS", 0x3032),
    ("CAVEAT", 0x3027),
    ("SURFACE_TYPE", 0x3033),
    ("RENDERABLE_TYPE", 0x3040),
    ("NATIVE_RENDERABLE", 0x302D),
    ("NATIVE_VISUAL_ID", 0x302E),
];

struct Egl {
    lib: Library,
}

impl Egl {
    fn f<T>(&self, name: &str) -> Option<libloading::Symbol<'_, T>> {
        unsafe { self.lib.get(name.as_bytes()) }.ok()
    }
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        "null".into()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

fn say(text: &str) {
    println!("{text}");
}

fn main() {
    let sdl = unsafe { Library::new("libSDL2-2.0.so.0") }.expect("libSDL2");
    unsafe {
        let init: libloading::Symbol<unsafe extern "C" fn(u32) -> c_int> =
            sdl.get(b"SDL_Init").unwrap();
        say(&format!("SDL_Init {}", init(0x20)));
        let create: libloading::Symbol<
            unsafe extern "C" fn(*const c_char, c_int, c_int, c_int, c_int, u32) -> *mut c_void,
        > = sdl.get(b"SDL_CreateWindow").unwrap();
        let title = CString::new("probe").unwrap();
        let window = create(title.as_ptr(), 0, 0, 1920, 1080, 0x4 | 0x1001);
        say(&format!("SDL_CreateWindow {window:?}"));
        let get_info: libloading::Symbol<unsafe extern "C" fn(*mut c_void, *mut WmInfo) -> c_int> =
            sdl.get(b"SDL_GetWindowWMInfo").unwrap();
        let mut info = WmInfo {
            version: [2, 0, 14],
            subsystem: 0,
            display: null_mut(),
            surface: null_mut(),
            rest: [0; 28],
        };
        say(&format!(
            "SDL_GetWindowWMInfo {}",
            get_info(window, &mut info)
        ));
        say(&format!(
            "subsystem {} wl_display {:?} wl_surface {:?}",
            info.subsystem, info.display, info.surface
        ));

        let egl = Egl {
            lib: Library::new("libEGL.so.1").expect("libEGL.so.1"),
        };
        let query: libloading::Symbol<unsafe extern "C" fn(Display, c_int) -> *const c_char> =
            egl.f("eglQueryString").unwrap();
        let get_error: libloading::Symbol<unsafe extern "C" fn() -> c_int> =
            egl.f("eglGetError").unwrap();
        let client = cstr(query(null_mut(), 0x3055));
        say(&format!("client extensions: {client}"));
        let proc_addr: libloading::Symbol<unsafe extern "C" fn(*const c_char) -> *mut c_void> =
            egl.f("eglGetProcAddress").unwrap();
        for name in [
            "eglGetPlatformDisplay",
            "eglGetPlatformDisplayEXT",
            "eglCreatePlatformWindowSurface",
            "eglCreatePlatformWindowSurfaceEXT",
        ] {
            let c = CString::new(name).unwrap();
            say(&format!("proc {name} {:?}", proc_addr(c.as_ptr())));
        }

        let wl_egl = Library::new("libwayland-egl.so.1").expect("libwayland-egl.so.1");
        let wl_create: libloading::Symbol<
            unsafe extern "C" fn(*mut c_void, c_int, c_int) -> *mut c_void,
        > = wl_egl.get(b"wl_egl_window_create").unwrap();
        let native = wl_create(info.surface, 1920, 1080);
        say(&format!("wl_egl_window_create {native:?}"));

        let legacy: libloading::Symbol<unsafe extern "C" fn(*mut c_void) -> Display> =
            egl.f("eglGetDisplay").unwrap();
        let mut candidates: Vec<(&str, Display)> =
            vec![("eglGetDisplay(wl_display)", legacy(info.display))];
        let gpd = proc_addr(c"eglGetPlatformDisplayEXT".as_ptr());
        if !gpd.is_null() {
            let f: unsafe extern "C" fn(u32, *mut c_void, *const c_int) -> Display =
                std::mem::transmute(gpd);
            candidates.push((
                "eglGetPlatformDisplayEXT(WAYLAND)",
                f(0x31D8, info.display, [0x3038].as_ptr()),
            ));
        }
        let gpd15 = proc_addr(c"eglGetPlatformDisplay".as_ptr());
        if !gpd15.is_null() {
            let f: unsafe extern "C" fn(u32, *mut c_void, *const isize) -> Display =
                std::mem::transmute(gpd15);
            candidates.push((
                "eglGetPlatformDisplay(WAYLAND)",
                f(0x31D8, info.display, [0x3038isize].as_ptr()),
            ));
        }

        let initialize: libloading::Symbol<
            unsafe extern "C" fn(Display, *mut c_int, *mut c_int) -> u32,
        > = egl.f("eglInitialize").unwrap();
        let get_configs: libloading::Symbol<
            unsafe extern "C" fn(Display, *mut Config, c_int, *mut c_int) -> u32,
        > = egl.f("eglGetConfigs").unwrap();
        let attrib: libloading::Symbol<
            unsafe extern "C" fn(Display, Config, c_int, *mut c_int) -> u32,
        > = egl.f("eglGetConfigAttrib").unwrap();
        let choose: libloading::Symbol<
            unsafe extern "C" fn(Display, *const c_int, *mut Config, c_int, *mut c_int) -> u32,
        > = egl.f("eglChooseConfig").unwrap();
        let destroy: libloading::Symbol<unsafe extern "C" fn(Display, *mut c_void) -> u32> =
            egl.f("eglDestroySurface").unwrap();
        let create_window: libloading::Symbol<
            unsafe extern "C" fn(Display, Config, *mut c_void, *const c_int) -> *mut c_void,
        > = egl.f("eglCreateWindowSurface").unwrap();

        for (label, dpy) in candidates {
            say(&format!("== {label}: display {dpy:?}"));
            if dpy.is_null() {
                say(&format!("   null display, eglGetError {:#x}", get_error()));
                continue;
            }
            let (mut major, mut minor) = (0, 0);
            let ok = initialize(dpy, &mut major, &mut minor);
            say(&format!(
                "   eglInitialize {ok} {major}.{minor} error {:#x}",
                get_error()
            ));
            if ok == 0 {
                continue;
            }
            for (n, key) in [
                ("VENDOR", 0x3053),
                ("VERSION", 0x3054),
                ("CLIENT_APIS", 0x308D),
                ("EXTENSIONS", 0x3055),
            ] {
                say(&format!("   {n}: {}", cstr(query(dpy, key))));
            }
            let mut count = 0;
            get_configs(dpy, null_mut(), 0, &mut count);
            let mut configs = vec![null_mut(); count.max(0) as usize];
            get_configs(dpy, configs.as_mut_ptr(), count, &mut count);
            say(&format!("   {count} configs"));
            for cfg in &configs {
                let mut line = format!("   {cfg:?}");
                for (n, k) in ATTRS {
                    let mut v = 0;
                    attrib(dpy, *cfg, *k, &mut v);
                    line.push_str(&format!(" {n}={v:#x}"));
                }
                say(&line);
            }
            let tiers: [(&str, Vec<c_int>); 3] = [
                ("window", vec![0x3033, 4, 0x3038]),
                (
                    "window+native-renderable",
                    vec![0x3033, 4, 0x302D, 1, 0x3038],
                ),
                (
                    "window+es3+rgba8888",
                    vec![
                        0x3033, 4, 0x3040, 0x40, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3038,
                    ],
                ),
            ];
            for (name, attrs) in tiers {
                let mut chosen = null_mut();
                let mut n = 0;
                let ok = choose(dpy, attrs.as_ptr(), &mut chosen, 1, &mut n);
                say(&format!(
                    "   eglChooseConfig {name}: ok {ok} count {n} config {chosen:?}"
                ));
                if ok != 0 && n > 0 && !native.is_null() {
                    let surf = create_window(dpy, chosen, native, [0x3038].as_ptr());
                    say(&format!(
                        "   eglCreateWindowSurface {name}: {surf:?} error {:#x}",
                        get_error()
                    ));
                    if !surf.is_null() {
                        destroy(dpy, surf);
                    }
                }
            }
        }
    }
}
