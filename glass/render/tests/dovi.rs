use dolby_vision::rpu::dovi_rpu::DoviRpu;
use dolby_vision::rpu::extension_metadata::blocks::ExtMetadataBlockLevel5;
use dolby_vision::rpu::generate::{GenerateConfig, GenerateProfile, VideoShot};
use dolby_vision::rpu::vdr_dm_data::CmVersion;
use glass_bench_render::dovi::*;

fn generated(profile: GenerateProfile) -> DoviRpu {
    let cfg = GenerateConfig {
        cm_version: CmVersion::V29,
        profile,
        long_play_mode: false,
        length: 1,
        source_min_pq: None,
        source_max_pq: None,
        l1_avg_pq_cm_version: None,
        level5: ExtMetadataBlockLevel5::default(),
        level6: None,
        level254: None,
        default_metadata_blocks: vec![],
        shots: vec![VideoShot {
            duration: 1,
            ..Default::default()
        }],
    };
    cfg.generate_rpu_list().unwrap().remove(0)
}

fn params_for(profile: GenerateProfile) -> DoviParams {
    let nal = generated(profile).write_hevc_unspec62_nalu().unwrap();
    DoviParams::from_nal(&nal).unwrap()
}

#[test]
fn a_generated_profile_5_rpu_parses_from_its_nal_bytes() {
    let p = params_for(GenerateProfile::Profile5);
    assert_eq!(p.profile, 5);
    assert_eq!(p.bl_bit_depth, 10);
    for c in &p.curves {
        assert_eq!(c.pivots, vec![0.0, 1023.0 / 1024.0]);
        assert_eq!(c.pieces, vec![Piece::Poly([0.0, 1.0, 0.0])]);
    }
    assert!((p.nonlinear[0][0] - 1.0).abs() < 1e-9);
    assert!((p.nonlinear[1][1] - (-933.0 / 8192.0)).abs() < 1e-9);
    assert!((p.offset[1] - 0.5).abs() < 1e-9);
    assert!((p.offset[0]).abs() < 1e-9);
}

#[test]
fn a_generated_profile_8_1_rpu_has_the_limited_range_matrix() {
    let p = params_for(GenerateProfile::Profile81);
    assert_eq!(p.profile, 8);
    assert!((p.nonlinear[0][0] - 9574.0 / 8192.0).abs() < 1e-9);
    assert!((p.offset[0] - 16.0 / 256.0).abs() < 1e-9);
}

#[test]
fn a_generated_profile_8_4_rpu_parses_with_its_static_reshaping() {
    let p = params_for(GenerateProfile::Profile84);
    assert_eq!(p.profile, 8);
    assert!(p.curves[0].pieces.len() > 1);
    assert!(
        p.curves[1]
            .pieces
            .iter()
            .any(|piece| matches!(piece, Piece::Mmr { .. }))
    );
}

#[test]
fn corrupt_and_foreign_nals_are_refused() {
    let mut nal = generated(GenerateProfile::Profile5)
        .write_hevc_unspec62_nalu()
        .unwrap();
    let n = nal.len();
    nal[n / 2] ^= 0x55;
    assert!(DoviParams::from_nal(&nal).is_err());
    assert!(DoviParams::from_nal(&[0, 0, 0, 1]).is_err());
    assert!(DoviParams::from_nal(&[1; 64]).is_err());
}

fn forward_ipt(p: &DoviParams, rgb_nits: [f64; 3]) -> [f64; 3] {
    let inv = |m: &[[f64; 3]; 3]| {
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
    };
    let mul = |m: &[[f64; 3]; 3], v: [f64; 3]| {
        [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
    };
    let lms = mul(&inv(&p.lms_to_rgb), rgb_nits);
    let nl = lms.map(|c| glass_bench_render::tonemap::pq_inverse_eotf::<f64>(c / 10000.0));
    let v = mul(&inv(&p.nonlinear), nl);
    [0, 1, 2].map(|i| v[i] + p.offset[i])
}

#[test]
fn profile_5_decode_inverts_the_ipt_encode() {
    let p = params_for(GenerateProfile::Profile5);
    let scale = 1024.0 / 1023.0;
    let colours = [
        [100.0, 100.0, 100.0],
        [500.0, 50.0, 20.0],
        [10.0, 300.0, 40.0],
        [5.0, 20.0, 400.0],
        [0.5, 0.5, 0.5],
    ];
    for rgb in colours {
        let ipt = forward_ipt(&p, rgb);
        let code = ipt.map(|c| c * scale);
        let back = dovi_light_nits(&p, code[0], code[1], code[2]);
        for i in 0..3 {
            let tol = 1e-4 * rgb[i].max(1.0);
            assert!((back[i] - rgb[i]).abs() < tol, "{rgb:?} -> {back:?}");
        }
    }
}

#[test]
fn polynomial_pieces_switch_at_the_pivot_and_follow_the_coefficients() {
    let mut p = params_for(GenerateProfile::Profile81);
    p.curves[0] = Curve {
        pivots: vec![0.0, 0.5, 1.0],
        pieces: vec![Piece::Poly([0.1, 0.5, 0.0]), Piece::Poly([0.0, 0.0, 1.0])],
    };
    let at = |x: f64| reshape(&p, [x, 0.5, 0.5])[0];
    let k = 1023.0 / 1024.0;
    assert!((at(0.2 / k) - (0.1 + 0.5 * 0.2)).abs() < 1e-12);
    assert!((at(0.4999 / k) - (0.1 + 0.5 * 0.4999)).abs() < 1e-12);
    assert!((at(0.5 / k) - 0.25).abs() < 1e-12);
    assert!((at(0.8 / k) - 0.64).abs() < 1e-12);
}

#[test]
fn mmr_pieces_follow_the_published_expansion() {
    let mut p = params_for(GenerateProfile::Profile81);
    let mut coef = [[0.0; MMR_TERMS]; 3];
    coef[0] = [0.1, 0.2, 0.3, 0.01, 0.02, 0.03, 0.04];
    coef[1] = [0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.25];
    p.curves[1] = Curve {
        pivots: vec![0.0, 1023.0 / 1024.0],
        pieces: vec![Piece::Mmr {
            order: 2,
            constant: 0.05,
            coef,
        }],
    };
    let (y, u, v) = (0.6, 0.3, 0.8);
    let k = 1023.0 / 1024.0;
    let got = reshape(&p, [y / k, u / k, v / k])[1];
    let (a, b, c) = (y, u, v);
    let x = [a * b, a * c, b * c, a * b * c];
    let mut want = 0.05;
    want += 0.1 * a + 0.2 * b + 0.3 * c + 0.01 * x[0] + 0.02 * x[1] + 0.03 * x[2] + 0.04 * x[3];
    want += 0.5 * a * a + 0.25 * x[3] * x[3];
    assert!((got - want.clamp(0.0, 1.0)).abs() < 1e-12, "{got} {want}");
}

#[test]
fn rpu_nal_scanner_finds_only_type_62() {
    let rpu = generated(GenerateProfile::Profile5)
        .write_hevc_unspec62_nalu()
        .unwrap();
    let mut stream = vec![0, 0, 0, 1, 0x40, 0x01, 1, 2, 3];
    stream.extend([0, 0, 1, 0x26, 0x01, 9, 9]);
    stream.extend([0, 0, 0, 1]);
    stream.extend(&rpu);
    stream.extend([0, 0, 1, 0x02, 0x01, 7]);
    let found = find_rpu_nals(&stream);
    assert_eq!(found.len(), 1);
    assert_eq!(DoviParams::from_nal(&found[0]).unwrap().profile, 5);
}
