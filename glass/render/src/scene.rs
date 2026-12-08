use glass_bench_core::geom::{Color, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(pub u32);

impl TextureId {
    pub const WHITE: TextureId = TextureId(0);
    pub(crate) const GLASS: TextureId = TextureId(u32::MAX);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub line_height: f32,
    pub color: Color,
    pub max_width: Option<f32>,
    pub max_lines: usize,
    pub align: TextAlign,
}

impl TextStyle {
    pub fn new(size: f32, weight: u16, color: Color) -> Self {
        Self {
            size,
            weight,
            line_height: 1.25,
            color,
            max_width: None,
            max_lines: 0,
            align: TextAlign::Left,
        }
    }

    pub fn width(mut self, w: f32) -> Self {
        self.max_width = Some(w);
        self
    }

    pub fn lines(mut self, n: usize) -> Self {
        self.max_lines = n;
        self
    }

    pub fn color_with(mut self, c: Color) -> Self {
        self.color = c;
        self
    }

    pub fn leading(mut self, k: f32) -> Self {
        self.line_height = k;
        self
    }

    pub fn align(mut self, a: TextAlign) -> Self {
        self.align = a;
        self
    }

    pub fn color(mut self, c: Color) -> Self {
        self.color = c;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Transform {
    pub s: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Transform {
    const IDENTITY: Transform = Transform {
        s: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    fn rect(&self, r: Rect) -> Rect {
        Rect::new(
            r.x * self.s + self.tx,
            r.y * self.s + self.ty,
            r.w * self.s,
            r.h * self.s,
        )
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Instance {
    pub rect: [f32; 4],
    pub c0: [f32; 4],
    pub c1: [f32; 4],
    pub uv: [f32; 4],
    pub clip: [f32; 4],
    pub grad: [f32; 2],
    pub misc: [f32; 4],
}

pub(crate) const KIND_FILL: f32 = 0.0;
pub(crate) const KIND_SHADOW: f32 = 1.0;
pub(crate) const KIND_RING: f32 = 2.0;
pub(crate) const KIND_IMAGE: f32 = 3.0;
pub(crate) const KIND_SHINE: f32 = 4.0;
pub(crate) const KIND_RADIAL: f32 = 5.0;

#[derive(Clone, Debug)]
pub(crate) struct TextItem {
    pub text: String,
    pub style: TextStyle,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub clip: Rect,
}

#[derive(Clone, Debug)]
pub(crate) enum Item {
    Quad(Instance, TextureId),
    Text(TextItem),
    Snapshot,
}

pub fn cover_uv(tex_size: (u32, u32), dest_aspect: f32, focus: (f32, f32)) -> Rect {
    let tw = tex_size.0.max(1) as f32;
    let th = tex_size.1.max(1) as f32;
    let tex_aspect = tw / th;
    let dest = dest_aspect.max(0.01);
    let (fx, fy) = (focus.0.clamp(0.0, 1.0), focus.1.clamp(0.0, 1.0));
    if tex_aspect > dest {
        let k = dest / tex_aspect;
        Rect::new((1.0 - k) * fx, 0.0, k, 1.0)
    } else {
        let k = tex_aspect / dest;
        Rect::new(0.0, (1.0 - k) * fy, 1.0, k)
    }
}

pub struct Painter {
    pub(crate) items: Vec<Item>,
    pub(crate) width: f32,
    pub(crate) height: f32,
    transforms: Vec<Transform>,
    clips: Vec<Rect>,
    alphas: Vec<f32>,
}

const HUGE: f32 = 1.0e7;

impl Painter {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            items: Vec::new(),
            width,
            height,
            transforms: vec![Transform::IDENTITY],
            clips: vec![Rect::new(-HUGE, -HUGE, HUGE * 2.0, HUGE * 2.0)],
            alphas: vec![1.0],
        }
    }

    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    fn xf(&self) -> Transform {
        *self.transforms.last().unwrap()
    }

    fn clip(&self) -> Rect {
        *self.clips.last().unwrap()
    }

    fn alpha_now(&self) -> f32 {
        *self.alphas.last().unwrap()
    }

    pub fn push_scale_about(&mut self, cx: f32, cy: f32, s: f32) {
        let t = self.xf();
        let ncx = cx * t.s + t.tx;
        let ncy = cy * t.s + t.ty;
        let ns = t.s * s;
        self.transforms.push(Transform {
            s: ns,
            tx: ncx - cx * ns,
            ty: ncy - cy * ns,
        });
    }

    pub fn push_translate(&mut self, dx: f32, dy: f32) {
        let t = self.xf();
        self.transforms.push(Transform {
            s: t.s,
            tx: t.tx + dx * t.s,
            ty: t.ty + dy * t.s,
        });
    }

    pub fn pop_transform(&mut self) {
        if self.transforms.len() > 1 {
            self.transforms.pop();
        }
    }

    pub fn push_clip(&mut self, r: Rect) {
        let t = self.xf().rect(r);
        let c = self
            .clip()
            .intersect(&t)
            .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
        self.clips.push(c);
    }

    pub fn pop_clip(&mut self) {
        if self.clips.len() > 1 {
            self.clips.pop();
        }
    }

    pub fn push_alpha(&mut self, a: f32) {
        let n = self.alpha_now() * a;
        self.alphas.push(n);
    }

    pub fn pop_alpha(&mut self) {
        if self.alphas.len() > 1 {
            self.alphas.pop();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn quad(
        &mut self,
        rect: Rect,
        c0: Color,
        c1: Color,
        uv: [f32; 4],
        grad: [f32; 2],
        misc: [f32; 4],
        tex: TextureId,
    ) {
        let t = self.xf();
        let a = self.alpha_now();
        let r = t.rect(rect);
        let mut m = misc;
        m[0] *= t.s;
        let kind = misc[2];
        if kind == crate::scene::KIND_SHADOW || kind == crate::scene::KIND_RING {
            m[1] *= t.s;
        }
        let c = self.clip();
        self.items.push(Item::Quad(
            Instance {
                rect: [r.x, r.y, r.w, r.h],
                c0: c0.fade(a).to_array(),
                c1: c1.fade(a).to_array(),
                uv,
                clip: [c.x, c.y, c.w, c.h],
                grad,
                misc: m,
            },
            tex,
        ));
    }

    pub fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        self.quad(
            rect,
            color,
            color,
            [0.0; 4],
            [0.0, 0.0],
            [radius, 0.0, KIND_FILL, 0.0],
            TextureId::WHITE,
        );
    }

    pub fn gradient(&mut self, rect: Rect, radius: f32, from: Color, to: Color, angle_deg: f32) {
        let a = angle_deg.to_radians();
        self.quad(
            rect,
            from,
            to,
            [0.0; 4],
            [a.sin(), -a.cos()],
            [radius, 0.0, KIND_FILL, 0.0],
            TextureId::WHITE,
        );
    }

    pub fn radial(&mut self, rect: Rect, radius: f32, inner: Color, outer: Color) {
        self.quad(
            rect,
            inner,
            outer,
            [0.0; 4],
            [0.0, 0.0],
            [radius, 0.0, KIND_RADIAL, 0.0],
            TextureId::WHITE,
        );
    }

    pub fn shadow(&mut self, rect: Rect, radius: f32, blur: f32, color: Color, dx: f32, dy: f32) {
        let t = self.xf();
        let sigma = (blur * 0.5).max(0.01);
        self.quad(
            rect.translate(dx, dy),
            color,
            color,
            [0.0; 4],
            [0.0, 0.0],
            [radius, sigma, KIND_SHADOW, 0.0],
            TextureId::WHITE,
        );
        let _ = t;
    }

    pub fn glow(&mut self, rect: Rect, radius: f32, blur: f32, color: Color) {
        self.shadow(rect, radius, blur, color, 0.0, 0.0);
    }

    pub fn ring(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        self.quad(
            rect,
            color,
            color,
            [0.0; 4],
            [0.0, 0.0],
            [radius, width, KIND_RING, 0.0],
            TextureId::WHITE,
        );
    }

    pub fn image(&mut self, tex: TextureId, rect: Rect, radius: f32, uv: Rect, tint: Color) {
        self.quad(
            rect,
            tint,
            tint,
            [uv.x, uv.y, uv.right(), uv.bottom()],
            [0.0, 0.0],
            [radius, 0.0, KIND_IMAGE, 0.0],
            tex,
        );
    }

    pub fn image_cover(
        &mut self,
        tex: TextureId,
        tex_size: (u32, u32),
        rect: Rect,
        radius: f32,
        focus: (f32, f32),
        tint: Color,
    ) {
        let uv = cover_uv(tex_size, rect.w / rect.h.max(1.0), focus);
        self.image(tex, rect, radius, uv, tint);
    }

    pub fn image_draws(&self) -> Vec<(TextureId, Rect, Rect)> {
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Quad(q, tex) if q.misc[2] == KIND_IMAGE => Some((
                    *tex,
                    Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3]),
                    Rect::new(q.uv[0], q.uv[1], q.uv[2] - q.uv[0], q.uv[3] - q.uv[1]),
                )),
                _ => None,
            })
            .collect()
    }

    pub fn shine(&mut self, rect: Rect, radius: f32, progress: f32, color: Color) {
        self.quad(
            rect,
            color,
            color,
            [0.0; 4],
            [0.0, 0.0],
            [radius, progress, KIND_SHINE, 0.0],
            TextureId::WHITE,
        );
    }

    pub fn snapshot_backdrop(&mut self) {
        self.items.push(Item::Snapshot);
    }

    pub fn blurred_backdrop(&mut self, rect: Rect, radius: f32, alpha: f32) {
        let (w, h) = (self.width, self.height);
        let uv = Rect::new(0.0, 0.0, 1.0, 1.0);
        let rel = self.xf().rect(rect);
        let uvr = Rect::new(rel.x / w, rel.y / h, rel.w / w, rel.h / h);
        let _ = uv;
        let c = Color::WHITE.alpha(alpha);
        self.quad(
            rect,
            c,
            c,
            [uvr.x, uvr.y, uvr.right(), uvr.bottom()],
            [0.0, 0.0],
            [radius, 0.0, KIND_IMAGE, 0.0],
            TextureId::GLASS,
        );
    }

    pub fn panel_rects(&self) -> Vec<Rect> {
        self.rects_of(KIND_FILL)
    }

    pub fn ring_rects(&self) -> Vec<Rect> {
        self.rects_of(KIND_RING)
    }

    fn rects_of(&self, kind: f32) -> Vec<Rect> {
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Quad(q, _)
                    if q.misc[2] == kind
                        && q.misc[0] > 4.0
                        && q.c0[3] >= 0.05
                        && q.rect[2] > 8.0
                        && q.rect[3] > 24.0
                        && q.rect[2] < self.width * 0.9
                        && q.rect[3] < self.height * 0.9 =>
                {
                    Some(Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3]))
                }
                _ => None,
            })
            .collect()
    }

    pub fn text_runs(&self) -> Vec<String> {
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) => Some(t.text.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn text_boxes(&self) -> Vec<(String, f32, f32, f32, f32)> {
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t)
                    if t.style.color.a > 0.05
                        && t.y + t.style.size * t.scale > t.clip.y
                        && t.y < t.clip.y + t.clip.h =>
                {
                    let lines = t.style.max_lines.max(1) as f32;
                    let chars = t.text.chars().count() as f32;
                    let want = (chars * t.style.size * 0.55
                        / t.style.max_width.unwrap_or(f32::MAX).max(1.0))
                    .ceil()
                    .max(1.0);
                    let lines = want.min(lines);
                    let w = t
                        .style
                        .max_width
                        .unwrap_or(t.text.chars().count() as f32 * t.style.size * 0.5);
                    let w = w.min(t.text.chars().count() as f32 * t.style.size * 0.55);
                    Some((
                        t.text.clone(),
                        t.x,
                        t.y,
                        w * t.scale,
                        t.style.size * 1.1 * lines * t.scale,
                    ))
                }
                _ => None,
            })
            .collect()
    }

    pub fn text(&mut self, x: f32, y: f32, text: &str, style: TextStyle) {
        if text.is_empty() {
            return;
        }
        let t = self.xf();
        let a = self.alpha_now();
        let mut st = style;
        st.color = st.color.fade(a);
        self.items.push(Item::Text(TextItem {
            text: text.to_string(),
            style: st,
            x: x * t.s + t.tx,
            y: y * t.s + t.ty,
            scale: t.s,
            clip: self.clip(),
        }));
    }
}
