use super::*;

pub const STRESS_TYPE: &str = "stress";

const LONG_TITLE: &str = "The Extraordinarily Long and Winding Chronicle of a Lighthouse Keeper's Daughter Who Crossed Seven Seas Looking for a Lost Orchestra";
const NO_SPACES: &str =
    "Supercalifragilisticexpialidocious_Unbroken_Title_Without_Any_Spaces_At_All_1234567890";
const CJK_TITLE: &str = "千と千尋の神隠し 長いタイトルのテスト映画 夜明けの港と灯台守";
const ACCENTED: &str = "Amélie à Zürich: Crème Brûlée, Ñandú et l'Œuvre Naïve";
const LONG_EPISODE: &str = "Episode with a very long name that goes on and on about the keeper, the boat and the storm that came in from the north";

const LONG_GENRE: &str = "Psychological Science Fiction Adventure Drama About Memory and Loss";

pub fn full_media() -> crate::badges::MediaInfo {
    crate::badges::MediaInfo {
        video: Some(crate::badges::VideoInfo {
            width: Some(3840),
            height: Some(2160),
            codec: Some("hevc".into()),
        }),
        audio: vec![crate::badges::AudioInfo {
            codec: Some("truehd".into()),
            channels: Some(8),
            spatial: Some("DolbyAtmos".into()),
            default: true,
            ..Default::default()
        }],
        subtitles: vec![crate::badges::SubtitleInfo {
            hearing_impaired: true,
            ..Default::default()
        }],
    }
}

fn overview_2000() -> String {
    let sentence = "The keeper climbs the stairs again and finds the lamp already burning, though nobody has been up there since the autumn storm took the supply boat. ";
    let mut s = String::new();
    while s.chars().count() < 2000 {
        s.push_str(sentence);
    }
    s.chars().take(2000).collect()
}

impl Demo {
    pub fn stress() -> Demo {
        Demo::stress_with_id(DEMO_ID)
    }

    pub fn stress_with_id(id: &str) -> Demo {
        let mut d = Demo::with_id(DEMO_ID);
        let mut add = |m: MediaItem| d.items.push(m);

        let mut long = MediaItem::new(mid("s-long"), MediaKind::Movie, LONG_TITLE);
        long.year = Some(2019);
        long.runtime_secs = Some(187 * 60);
        long.genres = vec![
            format!("{LONG_GENRE} and Other Things Too"),
            "Adventure".into(),
            "Drama".into(),
            "Thriller".into(),
            "Mystery".into(),
            "Romance".into(),
            "War".into(),
            "History".into(),
        ];
        long.colour = Some(crate::colour::ColourInfo::new(
            crate::colour::VideoRange::Hdr10Plus,
        ));
        long.media = full_media();
        long.content_rating = Some("TV-MA".into());
        long.overview = Some(overview_2000());
        long.rating = Some(7.4);
        long.cast = vec![
            "Maximilian Alexander Featherstonehaugh".into(),
            "Zoë Papadopoulos-Wainwright".into(),
            "Anan Vos".into(),
            "Tobias Rye".into(),
        ];
        long.artwork = art(fnv("s-long"), true);
        long.resume_secs = Some(30 * 60);
        add(long);

        let mut nospace = MediaItem::new(mid("s-nospace"), MediaKind::Movie, NO_SPACES);
        nospace.year = Some(2001);
        nospace.runtime_secs = Some(95 * 60);
        nospace.overview = Some("Short.".into());
        nospace.artwork = art(fnv("s-nospace"), true);
        nospace.resume_secs = Some(10 * 60);
        add(nospace);

        let mut cjk = MediaItem::new(mid("s-cjk"), MediaKind::Movie, CJK_TITLE);
        cjk.year = Some(2001);
        cjk.runtime_secs = Some(125 * 60);
        cjk.language = Some("ja".into());
        cjk.colour = Some(crate::colour::ColourInfo::new(
            crate::colour::VideoRange::Hlg,
        ));
        cjk.media = full_media();
        cjk.overview = Some(
            "十歳の少女が両親と引っ越す途中、不思議な世界に迷い込む。名前を奪われた少女は、湯屋で働きながら元の世界に戻る方法を探す。"
                .repeat(8),
        );
        cjk.artwork = art(fnv("s-cjk"), true);
        add(cjk);

        let mut acc = MediaItem::new(mid("s-accent"), MediaKind::Movie, ACCENTED);
        acc.year = Some(2004);
        acc.runtime_secs = Some(122 * 60);
        acc.genres = vec!["Comédie".into()];
        acc.content_rating = Some("Tous publics".into());
        acc.overview =
            Some("Une histoire naïve à Zürich, pleine d'œufs, de crèmes et d'été.".into());
        acc.artwork = art(fnv("s-accent"), true);
        add(acc);

        let scripts: [(&str, &str, &str); 5] = [
            (
                "s-arabic",
                "الرجل الذي باع العالم والرحلة الطويلة عبر البحار السبعة",
                "قصة طويلة عن حارس منارة يبحث عن الأوركسترا المفقودة. ",
            ),
            (
                "s-hebrew",
                "הסיפור הארוך של שומר המגדלור המחפש את התזמורת האבודה",
                "סיפור ארוך על שומר מגדלור בים. ",
            ),
            (
                "s-thai",
                "ต้มยำกุ้งและการเดินทางอันแสนยาวไกลข้ามทะเลเจ็ดแห่ง",
                "เรื่องราวยาวเกี่ยวกับผู้ดูแลประการบนหอคอย. ",
            ),
            (
                "s-hindi",
                "दंगल और लगान की लंबी कहानी जो सात समुद्रों पार तक जाती है",
                "लाइटहाउस कीपर की बेटी की लंबी कहानी. ",
            ),
            (
                "s-korean",
                "기생충과 올드보이 그리고 일곱 바다를 건넌 등대지기의 딸 이야기",
                "등대지기의 딸이 잃어버린 오케스트라를 찾는 긴 이야기. ",
            ),
        ];
        for (key, title, over) in scripts {
            let mut m = MediaItem::new(mid(key), MediaKind::Movie, title);
            m.year = Some(2010);
            m.runtime_secs = Some(110 * 60);
            m.overview = Some(over.repeat(6));
            m.artwork = art(fnv(key), true);
            add(m);
        }

        let mut bare = MediaItem::new(mid("s-bare"), MediaKind::Movie, "No artwork, no year");
        bare.resume_secs = Some(5 * 60);
        add(bare);

        let mut bare_show = MediaItem::new(mid("s-bare-show"), MediaKind::Show, LONG_TITLE);
        bare_show.next_up = Some("S1 E1".into());
        add(bare_show);

        for n in 1..=30u32 {
            let key = format!("s-shelf-{n}");
            let mut shelf = MediaItem::new(mid(&key), MediaKind::Show, format!("Shelf Show {n}"));
            shelf.year = Some(1990 + n as u16);
            shelf.child_count = Some(1);
            shelf.artwork = art(fnv(&key), true);
            add(shelf);
        }

        let mut show = MediaItem::new(
            mid("s-many"),
            MediaKind::Show,
            "Thirty Seasons of Harbour Lights",
        );
        show.year = Some(1994);
        show.genres = vec!["Drama".into()];
        show.content_rating = Some("TV-14".into());
        show.overview = Some(overview_2000());
        show.child_count = Some(30);
        show.artwork = art(fnv("s-many"), true);
        show.next_up = Some("S30 E1".into());
        add(show);
        for s in 1..=30u32 {
            let sid = format!("s-many-s{s}");
            let mut season = MediaItem::new(mid(&sid), MediaKind::Season, format!("Season {s}"));
            season.parent = Some(mid("s-many"));
            season.season_number = Some(s);
            let count = if s == 1 { 100 } else { 3 };
            season.child_count = Some(count);
            if s % 2 == 0 {
                season.artwork = art(fnv(&sid), false);
            }
            add(season);
            for e in 1..=count {
                let eid = format!("{sid}e{e}");
                let title = if e % 7 == 1 {
                    LONG_EPISODE.to_string()
                } else {
                    format!("Episode {e}")
                };
                let mut ep = MediaItem::new(mid(&eid), MediaKind::Episode, title);
                ep.parent = Some(mid(&sid));
                ep.season_number = Some(s);
                ep.episode_number = Some(e);
                if e % 3 != 0 {
                    ep.runtime_secs = Some(44 * 60);
                }
                if e % 5 == 0 {
                    ep.overview = Some(overview_2000());
                }
                if e % 2 == 0 {
                    ep.artwork = vec![Image {
                        kind: ImageKind::Thumb,
                        url: None,
                        blurhash: None,
                        accent: None,
                        size: None,
                        seed: fnv(&eid),
                    }];
                }
                add(ep);
            }
        }

        d.rename(id);
        d
    }
}
