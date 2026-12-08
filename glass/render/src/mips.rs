pub fn mip_count(w: u32, h: u32) -> u32 {
    32 - w.max(h).max(1).leading_zeros()
}

pub fn mip_bytes(w: u32, h: u32) -> usize {
    let mut total = 0usize;
    let (mut mw, mut mh) = (w.max(1), h.max(1));
    for _ in 0..mip_count(w, h) {
        total += (mw * mh * 4) as usize;
        mw = (mw / 2).max(1);
        mh = (mh / 2).max(1);
    }
    total
}

fn halve(src: &[u8], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let y0 = (y * 2).min(h - 1);
        let y1 = (y * 2 + 1).min(h - 1);
        for x in 0..nw {
            let x0 = (x * 2).min(w - 1);
            let x1 = (x * 2 + 1).min(w - 1);
            let o = ((y * nw + x) * 4) as usize;
            let taps = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
            let mut a = 0u32;
            let mut rgb = [0u32; 3];
            for (tx, ty) in taps {
                let i = ((ty * w + tx) * 4) as usize;
                let alpha = src[i + 3] as u32;
                a += alpha;
                for c in 0..3 {
                    rgb[c] += src[i + c] as u32 * alpha;
                }
            }
            let weight = a.max(1);
            if a == 0 {
                for c in 0..3 {
                    let sum: u32 = taps
                        .iter()
                        .map(|(tx, ty)| src[((ty * w + tx) * 4) as usize + c] as u32)
                        .sum();
                    out[o + c] = ((sum + 2) / 4) as u8;
                }
            } else {
                for c in 0..3 {
                    out[o + c] = ((rgb[c] + a / 2) / weight) as u8;
                }
            }
            out[o + 3] = ((a + 2) / 4) as u8;
        }
    }
    (nw, nh, out)
}

pub fn mip_chain(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(mip_bytes(w, h));
    out.extend_from_slice(rgba);
    let (mut cw, mut ch) = (w, h);
    let mut cur = rgba.to_vec();
    for _ in 1..mip_count(w, h) {
        let (nw, nh, next) = halve(&cur, cw, ch);
        out.extend_from_slice(&next);
        cur = next;
        cw = nw;
        ch = nh;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_has_every_level_down_to_one_pixel() {
        assert_eq!(mip_count(240, 360), 9);
        assert_eq!(mip_count(1, 1), 1);
        let rgba = vec![200u8; 5 * 3 * 4];
        let chain = mip_chain(5, 3, &rgba);
        assert_eq!(chain.len(), mip_bytes(5, 3));
        assert_eq!(chain.len(), (15 + 2 + 1) * 4);
    }

    #[test]
    fn a_checker_averages_to_grey() {
        let mut rgba = Vec::new();
        for y in 0..4u32 {
            for x in 0..4u32 {
                let v = if (x + y) % 2 == 0 { 255 } else { 0 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let chain = mip_chain(4, 4, &rgba);
        let level1 = &chain[64..64 + 16];
        assert!(level1.chunks(4).all(|p| (126..=129).contains(&p[0])));
    }

    #[test]
    fn transparent_texels_do_not_bleed_colour() {
        let rgba = [255, 0, 0, 255, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0];
        let chain = mip_chain(2, 2, &rgba);
        let top = &chain[16..20];
        assert_eq!(&top[..3], &[255, 0, 0]);
    }
}
