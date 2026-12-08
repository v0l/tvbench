use dolby_vision::rpu::dovi_rpu::DoviRpu;
use dolby_vision::rpu::rpu_data_mapping::DoviMappingMethod;
use glass_bench_core::Transfer;

use crate::tonemap::{
    HDR_VIDEO_FORMAT, PQ_PEAK_NITS, SDR_REFERENCE_WHITE_NITS, ToneMapper, ToneParams, bt2390_eetf,
    pq_eotf,
};

pub const MAX_PIECES: usize = 8;
pub const MMR_TERMS: usize = 7;
pub const UNIFORM_VEC4S: usize = 184;
const HEADER_VEC4S: usize = 10;
const COMP_VEC4S: usize = 58;
const PIVOT_VEC4S: usize = 2;
const COEFF_VEC4S: usize = 8;

const DOVI_LMS_TO_RGB: [[f64; 3]; 3] = [
    [3.064396767855625, -2.165961226711146, 0.1015574148869036],
    [-0.656131305402615, 1.785569412983412, -0.12943951030147],
    [0.0173606335005385, -0.04724453156454, 1.0298894699757705],
];

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Poly([f64; 3]),
    Mmr {
        order: usize,
        constant: f64,
        coef: [[f64; MMR_TERMS]; 3],
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub pivots: Vec<f64>,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DoviParams {
    pub profile: u8,
    pub curves: [Curve; 3],
    pub nonlinear: [[f64; 3]; 3],
    pub offset: [f64; 3],
    pub lms_to_rgb: [[f64; 3]; 3],
    pub source_min_nits: f64,
    pub source_max_nits: f64,
    pub bl_bit_depth: u32,
}

fn mat_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}

fn mat_vec(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

pub fn find_rpu_nals(stream: &[u8]) -> Vec<Vec<u8>> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 < stream.len() {
        if stream[i] == 0 && stream[i + 1] == 0 && stream[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::new();
    for (n, &s) in starts.iter().enumerate() {
        let mut end = starts.get(n + 1).map(|e| e - 3).unwrap_or(stream.len());
        while end > s && stream[end - 1] == 0 {
            end -= 1;
        }
        if (stream[s] >> 1) & 0x3f == 62 {
            out.push(stream[s..end].to_vec());
        }
    }
    out
}

fn nits_from_pq_code(code: u16) -> f64 {
    pq_eotf::<f64>(code as f64 / 4095.0) * PQ_PEAK_NITS
}

impl DoviParams {
    pub fn from_nal(nal: &[u8]) -> Result<DoviParams, String> {
        let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            DoviRpu::parse_unspec62_nalu(nal)
        }))
        .map_err(|_| "RPU uses a coding the parser does not implement".to_string())?;
        DoviParams::from_rpu(&parsed.map_err(|e| e.to_string())?)
    }

    pub fn from_rpu(rpu: &DoviRpu) -> Result<DoviParams, String> {
        let header = &rpu.header;
        if header.coefficient_data_type != 0 {
            return Err("float coefficients are not supported".into());
        }
        let mapping = rpu.rpu_data_mapping.as_ref().ok_or("RPU has no mapping")?;
        let dm = rpu.vdr_dm_data.as_ref().ok_or("RPU has no display data")?;
        let denom = header.coefficient_log2_denom as i32;
        let frac = 2f64.powi(-denom);
        let bl_bit_depth = (header.bl_bit_depth_minus8 + 8) as u32;
        let pivot_scale = 2f64.powi(-(bl_bit_depth as i32));
        let fixed = |int: i64, f: u64| int as f64 + f as f64 * frac;

        let mut curves = Vec::new();
        for curve in &mapping.curves {
            let pivots: Vec<f64> = curve
                .pivots
                .iter()
                .map(|p| *p as f64 * pivot_scale)
                .collect();
            let count = pivots.len().saturating_sub(1);
            if !(1..=MAX_PIECES).contains(&count) {
                return Err(format!("{count} pieces in a curve"));
            }
            if curve.polynomial.is_some() && curve.mmr.is_some() {
                return Err("a curve mixes polynomial and MMR pieces".into());
            }
            let mut pieces = Vec::new();
            match curve.mapping_idc {
                DoviMappingMethod::Polynomial => {
                    let poly = curve.polynomial.as_ref().ok_or("missing polynomial")?;
                    for i in 0..count {
                        let ints = poly.poly_coef_int.get(i).ok_or("short polynomial")?;
                        let fracs = poly.poly_coef.get(i).ok_or("short polynomial")?;
                        let mut c = [0.0; 3];
                        for k in 0..ints.len().min(3) {
                            c[k] = fixed(ints[k], fracs[k]);
                        }
                        pieces.push(Piece::Poly(c));
                    }
                }
                DoviMappingMethod::MMR => {
                    let mmr = curve.mmr.as_ref().ok_or("missing MMR")?;
                    for i in 0..count {
                        let order = *mmr.mmr_order_minus1.get(i).ok_or("short MMR")? as usize + 1;
                        let constant = fixed(mmr.mmr_constant_int[i], mmr.mmr_constant[i]);
                        let mut coef = [[0.0; MMR_TERMS]; 3];
                        for j in 0..order {
                            for k in 0..MMR_TERMS {
                                coef[j][k] =
                                    fixed(mmr.mmr_coef_int[i][j][k], mmr.mmr_coef[i][j][k]);
                            }
                        }
                        pieces.push(Piece::Mmr {
                            order,
                            constant,
                            coef,
                        });
                    }
                }
                DoviMappingMethod::Invalid => return Err("invalid mapping method".into()),
            }
            curves.push(Curve { pivots, pieces });
        }
        let curves: [Curve; 3] = curves.try_into().map_err(|_| "three curves")?;

        let c = |v: i16| v as f64 / 8192.0;
        let nonlinear = [
            [
                c(dm.ycc_to_rgb_coef0),
                c(dm.ycc_to_rgb_coef1),
                c(dm.ycc_to_rgb_coef2),
            ],
            [
                c(dm.ycc_to_rgb_coef3),
                c(dm.ycc_to_rgb_coef4),
                c(dm.ycc_to_rgb_coef5),
            ],
            [
                c(dm.ycc_to_rgb_coef6),
                c(dm.ycc_to_rgb_coef7),
                c(dm.ycc_to_rgb_coef8),
            ],
        ];
        let off = |v: u32| v as f64 / 268_435_456.0;
        let offset = [
            off(dm.ycc_to_rgb_offset0),
            off(dm.ycc_to_rgb_offset1),
            off(dm.ycc_to_rgb_offset2),
        ];
        let l = |v: i16| v as f64 / 16384.0;
        let linear = [
            [
                l(dm.rgb_to_lms_coef0),
                l(dm.rgb_to_lms_coef1),
                l(dm.rgb_to_lms_coef2),
            ],
            [
                l(dm.rgb_to_lms_coef3),
                l(dm.rgb_to_lms_coef4),
                l(dm.rgb_to_lms_coef5),
            ],
            [
                l(dm.rgb_to_lms_coef6),
                l(dm.rgb_to_lms_coef7),
                l(dm.rgb_to_lms_coef8),
            ],
        ];
        Ok(DoviParams {
            profile: rpu.dovi_profile,
            curves,
            nonlinear,
            offset,
            lms_to_rgb: mat_mul(DOVI_LMS_TO_RGB, linear),
            source_min_nits: nits_from_pq_code(dm.source_min_pq),
            source_max_nits: nits_from_pq_code(dm.source_max_pq).max(1.0),
            bl_bit_depth,
        })
    }

    pub fn tone(&self) -> ToneParams {
        let mut p = ToneParams::for_transfer(Transfer::Pq);
        p.source_peak_nits = self.source_max_nits;
        p.source_min_nits = self.source_min_nits;
        p
    }

    fn lo_hi(&self) -> ([f64; 3], [f64; 3]) {
        let lo = [0, 1, 2].map(|c| self.curves[c].pivots[0]);
        let hi = [0, 1, 2].map(|c| *self.curves[c].pivots.last().unwrap());
        (lo, hi)
    }

    pub fn uniform(&self) -> Vec<f32> {
        let mut u = vec![0f32; UNIFORM_VEC4S * 4];
        let mut put = |slot: usize, v: [f64; 4]| {
            for (i, x) in v.iter().enumerate() {
                u[slot * 4 + i] = *x as f32;
            }
        };
        for i in 0..3 {
            put(
                i,
                [
                    self.nonlinear[i][0],
                    self.nonlinear[i][1],
                    self.nonlinear[i][2],
                    0.0,
                ],
            );
            put(
                4 + i,
                [
                    self.lms_to_rgb[i][0],
                    self.lms_to_rgb[i][1],
                    self.lms_to_rgb[i][2],
                    0.0,
                ],
            );
        }
        put(3, [self.offset[0], self.offset[1], self.offset[2], 0.0]);
        let (lo, hi) = self.lo_hi();
        put(7, [lo[0], lo[1], lo[2], 0.0]);
        put(8, [hi[0], hi[1], hi[2], 0.0]);
        let scale = ((1u64 << self.bl_bit_depth) - 1) as f64 / (1u64 << self.bl_bit_depth) as f64;
        put(
            9,
            [
                self.curves[0].pivots.len() as f64,
                self.curves[1].pivots.len() as f64,
                self.curves[2].pivots.len() as f64,
                scale,
            ],
        );
        for (c, curve) in self.curves.iter().enumerate() {
            let base = HEADER_VEC4S + c * COMP_VEC4S;
            let interior = &curve.pivots[1..curve.pivots.len() - 1];
            for slot in 0..PIVOT_VEC4S {
                let v = [0, 1, 2, 3].map(|k| interior.get(slot * 4 + k).copied().unwrap_or(1e9));
                put(base + slot, v);
            }
            for (i, piece) in curve.pieces.iter().enumerate() {
                let coeff_slot = base + PIVOT_VEC4S + i;
                let mmr_slot = base + PIVOT_VEC4S + COEFF_VEC4S + i * 6;
                match piece {
                    Piece::Poly(c) => put(coeff_slot, [c[0], c[1], c[2], 0.0]),
                    Piece::Mmr {
                        order,
                        constant,
                        coef,
                    } => {
                        put(coeff_slot, [*constant, 0.0, 0.0, *order as f64]);
                        for (j, k) in coef.iter().enumerate().take(*order) {
                            put(mmr_slot + j * 2, [k[0], k[1], k[2], 0.0]);
                            put(mmr_slot + j * 2 + 1, [k[3], k[4], k[5], k[6]]);
                        }
                    }
                }
            }
        }
        u
    }
}

fn eval_piece(piece: &Piece, s: f64, sig: [f64; 3]) -> f64 {
    match piece {
        Piece::Poly(c) => (c[2] * s + c[1]) * s + c[0],
        Piece::Mmr {
            order,
            constant,
            coef,
        } => {
            let x = [
                sig[0] * sig[1],
                sig[0] * sig[2],
                sig[1] * sig[2],
                sig[0] * sig[1] * sig[2],
            ];
            let mut r = *constant;
            for (j, k) in coef.iter().enumerate().take(*order) {
                let p = (j + 1) as i32;
                for (t, s) in sig.iter().enumerate() {
                    r += k[t] * s.powi(p);
                }
                for (t, xv) in x.iter().enumerate() {
                    r += k[3 + t] * xv.powi(p);
                }
            }
            r
        }
    }
}

pub fn reshape(p: &DoviParams, code_normalised: [f64; 3]) -> [f64; 3] {
    let scale = ((1u64 << p.bl_bit_depth) - 1) as f64 / (1u64 << p.bl_bit_depth) as f64;
    let (lo, hi) = p.lo_hi();
    let sig = [0, 1, 2].map(|c| (code_normalised[c] * scale).clamp(lo[c], hi[c]));
    [0, 1, 2].map(|c| {
        let curve = &p.curves[c];
        let interior = &curve.pivots[1..curve.pivots.len() - 1];
        let idx = interior.iter().filter(|pv| sig[c] >= **pv).count();
        eval_piece(&curve.pieces[idx], sig[c], sig).clamp(0.0, 1.0)
    })
}

fn invert(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let c = |a: usize, b: usize, c: usize, d: usize| m[a][b] * m[c][d] - m[a][d] * m[c][b];
    [
        [
            c(1, 1, 2, 2) / det,
            -c(0, 1, 2, 2) / det,
            c(0, 1, 1, 2) / det,
        ],
        [
            -c(1, 0, 2, 2) / det,
            c(0, 0, 2, 2) / det,
            -c(0, 0, 1, 2) / det,
        ],
        [
            c(1, 0, 2, 1) / det,
            -c(0, 0, 2, 1) / det,
            c(0, 0, 1, 1) / det,
        ],
    ]
}

pub fn dovi_encode(p: &DoviParams, rgb_nits: [f64; 3]) -> [f64; 3] {
    let lms = mat_vec(&invert(&p.lms_to_rgb), rgb_nits);
    let nl = lms.map(|c| crate::tonemap::pq_inverse_eotf::<f64>(c / PQ_PEAK_NITS));
    let v = mat_vec(&invert(&p.nonlinear), nl);
    let scale = ((1u64 << p.bl_bit_depth) - 1) as f64 / (1u64 << p.bl_bit_depth) as f64;
    [0, 1, 2].map(|i| (v[i] + p.offset[i]) / scale)
}

pub fn dovi_light_nits(p: &DoviParams, y: f64, cb: f64, cr: f64) -> [f64; 3] {
    let ycc = reshape(p, [y, cb, cr]);
    let v = [0, 1, 2].map(|i| ycc[i] - p.offset[i]);
    let nl = mat_vec(&p.nonlinear, v);
    let lms = nl.map(|c| pq_eotf::<f64>(c) * PQ_PEAK_NITS);
    mat_vec(&p.lms_to_rgb, lms).map(|c| c.max(0.0))
}

fn tone_scaled(p: &DoviParams, light: [f64; 3], target_nits: f64) -> [f64; 3] {
    let luma = 0.2627 * light[0] + 0.6780 * light[1] + 0.0593 * light[2];
    let scale = if luma > 1e-6 {
        bt2390_eetf::<f64>(luma, p.source_max_nits, p.source_min_nits, target_nits) / luma
    } else {
        0.0
    };
    light.map(|c| c * scale)
}

pub fn dovi_hdr_linear(p: &DoviParams, y: f64, cb: f64, cr: f64, display_peak: f64) -> [f64; 3] {
    let light = dovi_light_nits(p, y, cb, cr);
    tone_scaled(p, light, display_peak).map(|c| c / SDR_REFERENCE_WHITE_NITS)
}

pub fn dovi_sdr_pixel(p: &DoviParams, y: f64, cb: f64, cr: f64) -> [f64; 3] {
    let light = dovi_light_nits(p, y, cb, cr);
    let sdr = tone_scaled(p, light, SDR_REFERENCE_WHITE_NITS).map(|c| c / SDR_REFERENCE_WHITE_NITS);
    let m = [
        [1.6605, -0.5876, -0.0728],
        [-0.1246, 1.1329, -0.0083],
        [-0.0182, -0.1006, 1.1187],
    ];
    mat_vec(&m, sdr).map(crate::tonemap::srgb_oetf)
}

const DOVI_WGSL: &str = include_str!("shaders/dovi_common.wgsl");

pub struct DoviMapper {
    sdr: ToneMapper,
    hdr: ToneMapper,
}

impl DoviMapper {
    pub fn new(device: &wgpu::Device, sdr_format: wgpu::TextureFormat) -> DoviMapper {
        let preamble = include_str!("shaders/tonemap_sdr.wgsl")
            .split("@fragment")
            .next()
            .unwrap();
        let sdr_body = format!(
            "{preamble}\n{DOVI_WGSL}\n{}",
            include_str!("shaders/dovi_sdr.wgsl")
        );
        let hdr_body = format!(
            "{preamble}\n{DOVI_WGSL}\n{}",
            include_str!("shaders/dovi_hdr.wgsl")
        );
        DoviMapper {
            sdr: ToneMapper::with_shader_extra(device, sdr_format, &sdr_body, true),
            hdr: ToneMapper::with_shader_extra(device, HDR_VIDEO_FORMAT, &hdr_body, true),
        }
    }

    pub fn draw_sdr(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        luma: &wgpu::Texture,
        chroma: &wgpu::Texture,
        params: &DoviParams,
        crop: [f32; 4],
    ) {
        let bytes = bytemuck::cast_slice::<f32, u8>(&params.uniform()).to_vec();
        self.sdr.draw_ext(
            device,
            pass,
            luma,
            chroma,
            &params.tone(),
            crop,
            Some(&bytes),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_hdr(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        luma: &wgpu::Texture,
        chroma: &wgpu::Texture,
        params: &DoviParams,
        display_peak_nits: f64,
        crop: [f32; 4],
    ) {
        let bytes = bytemuck::cast_slice::<f32, u8>(&params.uniform()).to_vec();
        let mut tone = params.tone();
        tone.target_white_nits = display_peak_nits;
        self.hdr
            .draw_ext(device, pass, luma, chroma, &tone, crop, Some(&bytes));
    }
}
