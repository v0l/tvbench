use glass_bench_core::geom::Rect;
use glass_bench_render::{Painter, Quality};
use glass_bench_soft::{PixelFormat, Soft};
use glass_bench_ui::effects::paint_stack;
use glass_bench_ui::{ColoredText, Colors, Fx, Stack, Tone, colored_text, glowing_backdrop};

use crate::theme::{self, Hue, STYLES};
use crate::ui;

pub const WORDMARK: &str = "tvbench";
const WORDMARK_RATIO: f32 = 200.0 / 1080.0;
const BAND_RATIO: f32 = 0.06;
const BAND_CENTRE: f32 = 0.62;
const BAND_X: f32 = 0.2;
const BAND_W: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FbBits {
    pub bits_per_pixel: u32,
    pub red: (u32, u32),
    pub green: (u32, u32),
    pub blue: (u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FbInfo {
    pub width: usize,
    pub height: usize,
    pub stride_bytes: usize,
    pub bits: FbBits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FbPlan {
    pub width: usize,
    pub height: usize,
    pub stride_px: usize,
    pub bytes_per_pixel: usize,
    pub format: PixelFormat,
    pub frame_bytes: usize,
}

fn mask(name: &str, (offset, length): (u32, u32)) -> Result<u32, String> {
    if length == 0 {
        return Err(format!(
            "{name} has length 0 (not a true colour framebuffer)"
        ));
    }
    if length >= 32 || offset + length > 32 {
        return Err(format!(
            "{name} field offset {offset} length {length} does not fit in 32 bits"
        ));
    }
    Ok(((1u32 << length) - 1) << offset)
}

pub fn pixel_format(bits: FbBits) -> Result<PixelFormat, String> {
    if bits.bits_per_pixel == 0 {
        return Err("bits_per_pixel is 0".into());
    }
    let red = mask("red", bits.red)?;
    let green = mask("green", bits.green)?;
    let blue = mask("blue", bits.blue)?;
    let format = PixelFormat::Bitmask { red, green, blue };
    if !format.usable() {
        return Err(format!(
            "masks overlap or are empty: red {red:#x}, green {green:#x}, blue {blue:#x} at {} bits per pixel",
            bits.bits_per_pixel
        ));
    }
    Ok(format)
}

pub fn plan(info: FbInfo) -> Result<FbPlan, String> {
    if info.width == 0 || info.height == 0 {
        return Err(format!(
            "framebuffer size {}x{} is empty",
            info.width, info.height
        ));
    }
    let format = pixel_format(info.bits)?;
    let bpp = info.bits.bits_per_pixel as usize;
    let bytes_per_pixel = bpp.div_ceil(8);
    let line = info.width * bytes_per_pixel;
    if info.stride_bytes < line {
        return Err(format!(
            "stride {} bytes is shorter than {} pixels at {bpp} bits per pixel ({line} bytes)",
            info.stride_bytes, info.width
        ));
    }
    let stride_px = info.stride_bytes / bytes_per_pixel;
    let frame_bytes = stride_px * info.height * bytes_per_pixel;
    Ok(FbPlan {
        width: info.width,
        height: info.height,
        stride_px,
        bytes_per_pixel,
        format,
        frame_bytes,
    })
}

pub fn painter(w: f32, h: f32) -> Painter {
    theme::install(STYLES[0]);
    let mut p = Painter::new(w, h);
    glowing_backdrop(
        &mut p,
        Rect::new(0.0, 0.0, w, h),
        ui::ink(),
        Hue::IconWash.color(),
        135.0,
        &[],
    );
    let band = h * BAND_RATIO;
    let size = h * WORDMARK_RATIO;
    let colors = Colors {
        paper: ui::paper(1.0),
        ink: ui::ink(),
        accent: Hue::IconBand.color(),
    };
    paint_stack(
        &mut p,
        &Stack::new().with(Fx::Fill {
            tone: Tone::Accent,
            a: 1.0,
        }),
        Rect::new(w * BAND_X, h * 0.5 + size * BAND_CENTRE, w * BAND_W, band),
        band * 0.5,
        1.0,
        &colors,
        Quality::Low,
    );
    colored_text(
        &mut p,
        (0.0, (h - size * 1.25) * 0.5),
        WORDMARK,
        ColoredText {
            size,
            weight: 700,
            color: colors.paper,
            width: Some(w),
            lines: 1,
            align: glass_bench_render::TextAlign::Center,
            leading: None,
        },
    );
    p
}

pub fn rasterise(w: usize, h: usize) -> Soft {
    let mut soft = Soft::new(w, h, Quality::Low, glass_bench_uefi::fonts());
    let p = painter(w as f32, h as f32);
    soft.render(&p);
    soft
}

pub fn write_frame(soft: &Soft, info: &FbInfo, out: &mut [u8]) -> Result<FbPlan, String> {
    let plan = plan(*info)?;
    if out.len() < plan.frame_bytes {
        return Err(format!(
            "framebuffer buffer is {} bytes, the frame needs {}",
            out.len(),
            plan.frame_bytes
        ));
    }
    let rgba = soft.rgba();
    let (sw, sh) = soft.size();
    if sw != plan.width || sh != plan.height {
        return Err(format!(
            "splash is {sw}x{sh} but the framebuffer is {}x{}",
            plan.width, plan.height
        ));
    }
    for y in 0..plan.height {
        for x in 0..plan.width {
            let s = (y * plan.width + x) * 4;
            let v = plan.format.pack(rgba[s], rgba[s + 1], rgba[s + 2]);
            let d = y * info.stride_bytes + x * plan.bytes_per_pixel;
            let bytes = v.to_le_bytes();
            out[d..d + plan.bytes_per_pixel].copy_from_slice(&bytes[..plan.bytes_per_pixel]);
        }
    }
    Ok(plan)
}

pub fn describe(info: &FbInfo) -> String {
    match plan(*info) {
        Ok(p) => format!(
            "{}x{} {} bpp stride {} bytes -> {} bytes per pixel, {}, stride {} pixels, frame {} bytes",
            info.width,
            info.height,
            info.bits.bits_per_pixel,
            info.stride_bytes,
            p.bytes_per_pixel,
            format_name(p.format),
            p.stride_px,
            p.frame_bytes
        ),
        Err(e) => format!(
            "{}x{} {} bpp stride {} bytes -> refused: {e}",
            info.width, info.height, info.bits.bits_per_pixel, info.stride_bytes
        ),
    }
}

fn format_name(f: PixelFormat) -> String {
    match f {
        PixelFormat::Rgb => "rgb".into(),
        PixelFormat::Bgr => "bgr".into(),
        PixelFormat::Bitmask { red, green, blue } => {
            format!("bitmask red {red:#x} green {green:#x} blue {blue:#x}")
        }
    }
}

pub fn paint_png(path: &std::path::Path, w: u32, h: u32) -> Result<String, String> {
    let soft = rasterise(w as usize, h as usize);
    let (sw, sh) = soft.size();
    glass_bench_render::image_out::write_png(path, sw as u32, sh as u32, soft.rgba())
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(format!("wrote {} {sw}x{sh}", path.display()))
}

pub const USAGE: &str = "usage: tvbench-splash show [--fb DEV] [--tty DEV] [--until FILE]\n       tvbench-splash release [--tty DEV]\n       tvbench-splash check [--fb DEV]\n       tvbench-splash paint --out FILE [--width N] [--height N]";

#[cfg(all(target_os = "linux", feature = "os"))]
pub use fb::{check, cli, read_info, release, show, wait_for_device};

#[cfg(all(target_os = "linux", feature = "os"))]
mod fb {
    #![allow(unsafe_code)]

    use std::ffi::CString;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::time::Duration;

    use super::{FbBits, FbInfo, USAGE, describe, paint_png, plan, rasterise, write_frame};

    const POLL: Duration = Duration::from_millis(50);

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Bitfield {
        offset: u32,
        length: u32,
        msb_right: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct VarScreeninfo {
        xres: u32,
        yres: u32,
        xres_virtual: u32,
        yres_virtual: u32,
        xoffset: u32,
        yoffset: u32,
        bits_per_pixel: u32,
        grayscale: u32,
        red: Bitfield,
        green: Bitfield,
        blue: Bitfield,
        transp: Bitfield,
        nonstd: u32,
        activate: u32,
        height: u32,
        width: u32,
        accel_flags: u32,
        pixclock: u32,
        left_margin: u32,
        right_margin: u32,
        upper_margin: u32,
        lower_margin: u32,
        hsync_len: u32,
        vsync_len: u32,
        sync: u32,
        vmode: u32,
        rotate: u32,
        colorspace: u32,
        reserved: [u32; 4],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FixScreeninfo {
        id: [u8; 16],
        smem_start: usize,
        smem_len: u32,
        kind: u32,
        type_aux: u32,
        visual: u32,
        xpanstep: u16,
        ypanstep: u16,
        ywrapstep: u16,
        line_length: u32,
        mmio_start: usize,
        mmio_len: u32,
        accel: u32,
        capabilities: u16,
        reserved: [u16; 2],
    }

    const FBIOGET_VSCREENINFO: libc::c_ulong = 0x4600;
    const FBIOGET_FSCREENINFO: libc::c_ulong = 0x4602;
    const KDSETMODE: libc::c_ulong = 0x4B3A;
    const KD_TEXT: libc::c_int = 0x00;
    const KD_GRAPHICS: libc::c_int = 0x01;

    fn open(path: &str) -> Result<OwnedFd, String> {
        let c = CString::new(path).map_err(|_| format!("{path} has a nul byte"))?;
        let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
        if fd < 0 {
            return Err(format!("open {path}: {}", std::io::Error::last_os_error()));
        }
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    pub fn read_info(fd: &OwnedFd) -> Result<FbInfo, String> {
        let mut var = VarScreeninfo::default();
        let r = unsafe { libc::ioctl(fd.as_raw_fd(), FBIOGET_VSCREENINFO, &mut var) };
        if r < 0 {
            return Err(format!(
                "FBIOGET_VSCREENINFO: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut fix: FixScreeninfo = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::ioctl(fd.as_raw_fd(), FBIOGET_FSCREENINFO, &mut fix) };
        if r < 0 {
            return Err(format!(
                "FBIOGET_FSCREENINFO: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(FbInfo {
            width: var.xres as usize,
            height: var.yres as usize,
            stride_bytes: fix.line_length as usize,
            bits: FbBits {
                bits_per_pixel: var.bits_per_pixel,
                red: (var.red.offset, var.red.length),
                green: (var.green.offset, var.green.length),
                blue: (var.blue.offset, var.blue.length),
            },
        })
    }

    pub fn wait_for_device(path: &str, until: &str) -> bool {
        let device = std::path::Path::new(path);
        let marker = std::path::Path::new(until);
        if device.exists() {
            return true;
        }
        log::info!("waiting for {path}, stopping when {until} appears");
        let started = std::time::Instant::now();
        while !device.exists() {
            if marker.exists() {
                log::info!("{until} appeared before {path}, nothing painted");
                return false;
            }
            std::thread::sleep(POLL);
        }
        log::info!(
            "{path} appeared after {:.1} ms",
            started.elapsed().as_secs_f32() * 1000.0
        );
        true
    }

    pub fn show(fb_path: &str, tty_path: &str, until: &str) -> Result<String, String> {
        if !wait_for_device(fb_path, until) {
            return Ok(format!("{until} appeared before {fb_path}, nothing painted"));
        }
        let fd = open(fb_path)?;
        let info = read_info(&fd)?;
        let plan = plan(info)?;
        let tty = open(tty_path)?;
        let len = info.stride_bytes * info.height;
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(format!(
                "mmap {fb_path}: {}",
                std::io::Error::last_os_error()
            ));
        }
        let started = std::time::Instant::now();
        let soft = rasterise(plan.width, plan.height);
        let painted = {
            let mapped = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, len) };
            write_frame(&soft, &info, mapped)
        };
        unsafe { libc::munmap(ptr, len) };
        let plan = painted?;
        if unsafe { libc::ioctl(tty.as_raw_fd(), KDSETMODE, KD_GRAPHICS) } < 0 {
            return Err(format!(
                "KDSETMODE KD_GRAPHICS on {tty_path}: {}",
                std::io::Error::last_os_error()
            ));
        }
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        log::info!(
            "painted {}x{} {} bits per pixel stride {} bytes in {:.1} ms, waiting for {until}",
            plan.width,
            plan.height,
            info.bits.bits_per_pixel,
            info.stride_bytes,
            ms
        );
        while !std::path::Path::new(until).exists() {
            std::thread::sleep(POLL);
        }
        let total = started.elapsed().as_secs_f32() * 1000.0;
        Ok(format!(
            "splash {}x{} {} bpp painted in {:.1} ms, {until} appeared {:.1} ms later",
            plan.width,
            plan.height,
            info.bits.bits_per_pixel,
            ms,
            total - ms
        ))
    }

    pub fn release(tty_path: &str) -> Result<(), String> {
        let tty = open(tty_path)?;
        if unsafe { libc::ioctl(tty.as_raw_fd(), KDSETMODE, KD_TEXT) } < 0 {
            return Err(format!(
                "KDSETMODE KD_TEXT on {tty_path}: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub fn check(fb_path: &str) -> Result<String, String> {
        let fd = open(fb_path)?;
        let info = read_info(&fd)?;
        let text = describe(&info);
        match plan(info) {
            Ok(_) => Ok(text),
            Err(_) => Err(text),
        }
    }

    pub fn cli(args: &[String]) -> Result<String, (u8, String)> {
        let usage = || (2, USAGE.to_string());
        let mut fb = "/dev/fb0".to_string();
        let mut tty = "/dev/tty1".to_string();
        let mut until = std::env::var("TVBENCH_FIRST_FRAME")
            .unwrap_or_else(|_| "/run/tvbench/first-frame".into());
        let mut out = None;
        let mut width = 1920u32;
        let mut height = 1080u32;
        let mut it = args.iter();
        let cmd = it.next().map(String::as_str).unwrap_or("show");
        match cmd {
            "-h" | "--help" | "help" => return Ok(USAGE.to_string()),
            "show" | "release" | "check" | "paint" => {}
            _ => return Err(usage()),
        }
        while let Some(a) = it.next() {
            let mut value = |name: &str| {
                it.next()
                    .cloned()
                    .ok_or_else(|| (2, format!("{name} needs a value\n{USAGE}")))
            };
            match a.as_str() {
                "--fb" if cmd != "paint" => fb = value("--fb")?,
                "--tty" if cmd == "show" || cmd == "release" => tty = value("--tty")?,
                "--until" if cmd == "show" => until = value("--until")?,
                "--out" if cmd == "paint" => out = Some(value("--out")?),
                "--width" if cmd == "paint" => {
                    width = value("--width")?
                        .parse()
                        .map_err(|_| (2, "--width must be a number".to_string()))?
                }
                "--height" if cmd == "paint" => {
                    height = value("--height")?
                        .parse()
                        .map_err(|_| (2, "--height must be a number".to_string()))?
                }
                other => return Err((2, format!("unknown argument {other}\n{USAGE}"))),
            }
        }
        let one = |r: Result<String, String>| r.map_err(|e| (1, e));
        match cmd {
            "check" => one(check(&fb)),
            "release" => one(release(&tty).map(|()| format!("released {tty} to text mode"))),
            "show" => one(show(&fb, &tty, &until)),
            "paint" => {
                let path = out.ok_or_else(|| (2, format!("paint needs --out FILE\n{USAGE}")))?;
                if width == 0 || height == 0 {
                    return Err((2, "--width and --height must be positive".to_string()));
                }
                one(paint_png(std::path::Path::new(&path), width, height))
            }
            _ => Err(usage()),
        }
    }
}
