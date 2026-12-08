pub const FAMILY: &str = "Inter";

pub const INTER: [&[u8]; 3] = [
    include_bytes!("../fonts/Inter-Regular.ttf"),
    include_bytes!("../fonts/Inter-Medium.ttf"),
    include_bytes!("../fonts/Inter-Bold.ttf"),
];

pub const FALLBACKS: [&[u8]; 9] = [
    include_bytes!("../fonts/NotoSansCJK-Subset-Regular.otf"),
    include_bytes!("../fonts/NotoSansArabic-Regular.ttf"),
    include_bytes!("../fonts/NotoSansArabic-Bold.ttf"),
    include_bytes!("../fonts/NotoSansHebrew-Regular.ttf"),
    include_bytes!("../fonts/NotoSansHebrew-Bold.ttf"),
    include_bytes!("../fonts/NotoSansThai-Regular.ttf"),
    include_bytes!("../fonts/NotoSansThai-Bold.ttf"),
    include_bytes!("../fonts/NotoSansDevanagari-Regular.ttf"),
    include_bytes!("../fonts/NotoSansDevanagari-Bold.ttf"),
];

pub fn all() -> Vec<&'static [u8]> {
    INTER.iter().chain(FALLBACKS.iter()).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_font_is_a_font_file() {
        for f in all() {
            assert!(f.len() > 1000);
            assert!(matches!(&f[..4], b"\0\x01\0\0" | b"OTTO" | b"true"));
        }
        assert_eq!(all().len(), 12);
    }
}
