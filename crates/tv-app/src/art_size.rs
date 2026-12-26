pub const BUCKETS: [u32; 8] = [256, 384, 512, 768, 1280, 1920, 2560, 3840];
pub const PLACEHOLDER_WIDTH: u32 = 512;
pub const BACKDROP_LIVE_GROUPS: usize = 2;
pub const BACKDROP_MEM_SHARE: u64 = 8;
pub const WEBOS_MEM_AVAILABLE: u64 = 300 << 20;
pub const UPLOAD_BYTES_PER_FRAME: usize = 1920 * 1080 * 4;
const BYTES_PER_PIXEL: u64 = 4;
const MIP_NUM: u64 = 4;
const MIP_DEN: u64 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Backdrop,
    Poster,
    Still,
}

pub fn bucket_up(w: u32) -> u32 {
    BUCKETS
        .iter()
        .copied()
        .find(|b| *b >= w)
        .unwrap_or(BUCKETS[BUCKETS.len() - 1])
}

pub fn height_for(role: Role, w: u32) -> u32 {
    match role {
        Role::Poster => (w * 3).div_ceil(2),
        Role::Still | Role::Backdrop => (w * 9).div_ceil(16),
    }
}

pub fn texture_bytes(w: u32, h: u32) -> u64 {
    w as u64 * h as u64 * BYTES_PER_PIXEL * MIP_NUM / MIP_DEN
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_dim: u32,
    pub budget_bytes: u64,
}

pub fn memory_for_art(available: u64, total: u64, group: Option<(u64, u64)>) -> u64 {
    match group {
        Some((limit, free)) if limit < total => available.min(free),
        _ => available,
    }
}

pub fn mem_available_bytes() -> Option<u64> {
    let mut system = sysinfo::System::new().ok()?;
    system.refresh_memory();
    let group = system
        .cgroup_limits()
        .map(|g| (g.total_memory, g.free_memory));
    let bytes = memory_for_art(system.available_memory(), system.total_memory(), group);
    Some(bytes).filter(|bytes| *bytes > 0)
}

impl Limits {
    pub fn new(max_dim: u32, mem_available: u64) -> Limits {
        Limits {
            max_dim,
            budget_bytes: mem_available / BACKDROP_MEM_SHARE,
        }
    }

    pub fn detect(max_dim: u32) -> Limits {
        Limits::new(
            max_dim,
            mem_available_bytes().unwrap_or(WEBOS_MEM_AVAILABLE),
        )
    }

    pub fn group_bytes(w: u32) -> u64 {
        texture_bytes(w, height_for(Role::Backdrop, w))
            + texture_bytes(
                PLACEHOLDER_WIDTH,
                height_for(Role::Backdrop, PLACEHOLDER_WIDTH),
            )
    }

    pub fn max_backdrop_width(&self) -> u32 {
        BUCKETS
            .iter()
            .rev()
            .copied()
            .find(|w| {
                *w <= self.max_dim
                    && BACKDROP_LIVE_GROUPS as u64 * Limits::group_bytes(*w) <= self.budget_bytes
            })
            .unwrap_or(PLACEHOLDER_WIDTH)
    }
}

pub fn backdrop_width(drawn_px: u32, source_w: Option<u32>, limits: &Limits) -> u32 {
    let mut w = bucket_up(drawn_px).min(limits.max_backdrop_width());
    if let Some(s) = source_w {
        w = w.min(s);
    }
    w.max(1)
}

pub fn tile_size(role: Role, drawn_px: u32, limits: &Limits) -> (u32, u32) {
    let w = bucket_up(drawn_px).min(limits.max_dim);
    (w, height_for(role, w))
}

pub fn request_size(
    role: Role,
    drawn_px: u32,
    source_w: Option<u32>,
    limits: &Limits,
) -> (u32, u32) {
    match role {
        Role::Backdrop => (backdrop_width(drawn_px, source_w, limits), 0),
        _ => tile_size(role, drawn_px, limits),
    }
}
