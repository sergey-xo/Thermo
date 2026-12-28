use crate::model::{Kind, Theme, Zone, MAX_TRANSPARENCY};
use fontdue::{Font, FontSettings};
use tiny_skia::*;

pub const WHITE: u32 = 0xf7f9ff;
pub const MUTED: u32 = 0xb3bdcd;
pub const GRAY: u32 = 0x8c99ae;
pub const GREEN: u32 = 0x40e883;
pub const YELLOW: u32 = 0xffcf43;
pub const RED: u32 = 0xff595e;
pub const SKY: u32 = 0x8fccff;
pub const WIDGET_RADIUS: f32 = 29.;
const PAPER: u32 = 0xfaf9f5;
const BLACK: u32 = 0x000000;
const DARK_TRACK: u32 = 0x8995ac;
const LIGHT_TRACK: u32 = 0xe5e7eb;

impl Theme {
    pub fn ink(self, dark_color: u32) -> u32 {
        match self {
            Self::Dark => dark_color,
            Self::Light => BLACK,
        }
    }
}
pub fn zone_color(z: Zone) -> u32 {
    match z {
        Zone::Cool => GREEN,
        Zone::Normal => YELLOW,
        Zone::Hot => RED,
        Zone::Missing => GRAY,
    }
}
pub struct Fonts {
    pub normal: Font,
    pub bold: Font,
}
impl Fonts {
    pub fn load() -> Self {
        let options = FontSettings {
            scale: 48.0,
            ..Default::default()
        };
        Self {
            normal: Font::from_bytes(include_bytes!("../assets/Inter500.ttf") as &[u8], options)
                .unwrap(),
            bold: Font::from_bytes(include_bytes!("../assets/Inter640.ttf") as &[u8], options)
                .unwrap(),
        }
    }
}
pub struct Canvas<'a> {
    pub pm: Pixmap,
    theme: Theme,
    widget_size: Option<(f32, f32)>,
    s: f32,
    fonts: &'a Fonts,
    tx: Transform,
}
fn rgb(c: u32, a: u8) -> Color {
    Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, a)
}
fn solid(c: u32, a: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(rgb(c, a));
    paint
}
fn stroke_style(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}
fn round(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let k = 0.5522848 * r;
    let (u, v) = (x + w, y + h);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(u - r, y);
    p.cubic_to(u - r + k, y, u, y + r - k, u, y + r);
    p.line_to(u, v - r);
    p.cubic_to(u, v - r + k, u - r + k, v, u - r, v);
    p.line_to(x + r, v);
    p.cubic_to(x + r - k, v, x, v - r + k, x, v - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    p.close();
    p.finish().unwrap()
}
fn line_path(v: &[(f32, f32)]) -> Path {
    let mut p = PathBuilder::new();
    p.move_to(v[0].0, v[0].1);
    for &(x, y) in &v[1..] {
        p.line_to(x, y)
    }
    p.finish().unwrap()
}
impl<'a> Canvas<'a> {
    pub fn new(w: f32, h: f32, s: f32, fonts: &'a Fonts) -> Self {
        let pm = Pixmap::new((s * w).ceil() as u32, (s * h).ceil() as u32).unwrap();
        Self::from_pixmap(pm, s, fonts)
    }
    pub fn from_pixmap(pm: Pixmap, s: f32, fonts: &'a Fonts) -> Self {
        Self {
            pm,
            theme: Theme::Dark,
            widget_size: None,
            s,
            fonts,
            tx: Transform::from_scale(s, s),
        }
    }
    pub fn with_theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }
    fn fill(&mut self, path: &Path, p: &Paint) {
        self.pm.fill_path(path, p, FillRule::Winding, self.tx, None);
    }
    fn stroke(&mut self, path: &Path, width: f32, c: u32, a: u8) {
        let st = stroke_style(width);
        self.pm.stroke_path(path, &solid(c, a), &st, self.tx, None)
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32, a: u8) {
        self.fill(&round(x, y, w, h, r), &solid(c, a))
    }
    pub fn menu_shadow(&mut self, x: f32, y: f32, w: f32, h: f32) {
        // The opaque panel covers the interior. Only blend the visible rim.
        let inner = Rect::from_xywh(x + 5., y + 5., w - 10., h - 10.);
        for n in (1..=5).rev() {
            let d = n as f32;
            let mut path = PathBuilder::new();
            path.push_path(&round(x - d, y - d + 1., w + d * 2., h + d * 2., 4. + d));
            if let Some(rect) = inner {
                path.push_rect(rect);
            }
            self.pm.fill_path(
                &path.finish().unwrap(),
                &solid(0, 6 + (5 - n) * 4),
                FillRule::EvenOdd,
                self.tx,
                None,
            );
        }
    }
    pub fn dot(&mut self, x: f32, y: f32, r: f32, c: u32, a: u8) {
        self.fill(&PathBuilder::from_circle(x, y, r).unwrap(), &solid(c, a))
    }
    pub fn line(&mut self, v: &[(f32, f32)], width: f32, c: u32, a: u8) {
        self.stroke(&line_path(v), width, c, a)
    }
    pub fn surface(&mut self, w: f32, h: f32, panel: bool) {
        self.background(w, h, panel, 0)
    }
    pub fn background(&mut self, w: f32, h: f32, panel: bool, transparency: u32) {
        let radius = if panel { 25. } else { WIDGET_RADIUS };
        let shape = round(0.65, 0.65, w - 1.3, h - 1.3, radius);
        let opacity = ((255 * (100 - transparency.min(MAX_TRANSPARENCY)) + 50) / 100) as u8;
        self.widget_size = (!panel).then_some((w, h));
        if self.theme == Theme::Light {
            self.fill(&shape, &solid(PAPER, if panel { 255 } else { opacity }));
            self.stroke(&shape, 1.1, BLACK, 34);
            return;
        }
        let p = Self::dark_gradient(w, h, if panel { 253 } else { opacity }, |c| c);
        self.fill(&shape, &p);
        self.stroke(&shape, 1.1, 0xffffff, 40);
    }
    fn dark_gradient(w: f32, h: f32, opacity: u8, map: impl Fn(u32) -> u32) -> Paint<'static> {
        let mut p = Paint::default();
        let stop = |at, color| GradientStop::new(at, rgb(map(color), opacity));
        p.shader = LinearGradient::new(
            Point::from_xy(0., 0.),
            Point::from_xy(w * 0.78, h * 1.35),
            vec![stop(0., 0x282f40), stop(0.54, 0x1c2331), stop(1., 0x181e2a)],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap();
        p
    }
    // Dark tracks and some icon details used to be tints on top of the
    // gradient. Preblend just those tints so the desktop cannot bleed through.
    fn gauge_paint(&self, color: u32, alpha: u8) -> Paint<'static> {
        if self.theme == Theme::Light || alpha == 255 {
            return solid(color, 255);
        }
        let Some((w, h)) = self.widget_size else {
            return solid(color, alpha);
        };
        let a = u32::from(alpha);
        Self::dark_gradient(w, h, 255, |bg| {
            let channel = |shift: u32| {
                let b = (bg >> shift) & 255;
                let f = (color >> shift) & 255;
                ((f * a + b * (255 - a) + 127) / 255) << shift
            };
            channel(16) | channel(8) | channel(0)
        })
    }
    // Text is rasterised once per repaint at the actual monitor scale, directly into
    // the premultiplied surface used by UpdateLayeredWindow. x is centre or left.
    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        text: &str,
        c: u32,
        bold: bool,
        center: bool,
        max: f32,
    ) {
        let c = self.theme.ink(c);
        let font = if bold {
            &self.fonts.bold
        } else {
            &self.fonts.normal
        };
        let size = size * self.s;
        let width = (max * self.s).max(0.);
        let measure = |ch: char| font.metrics(ch, size).advance_width;
        let mut s = String::new();
        let mut total = 0.;
        for ch in text.chars() {
            let advance = measure(ch);
            if total + advance > width {
                let el = measure('…');
                while total + el > width && !s.is_empty() {
                    total -= measure(s.pop().unwrap())
                }
                s.push('…');
                total += el;
                break;
            }
            s.push(ch);
            total += advance;
        }
        let mut pen = x * self.s - if center { total * 0.5 } else { 0.0 };
        let baseline = (y * self.s).round() as i32;
        let (w, h) = (self.pm.width() as i32, self.pm.height() as i32);
        let data = self.pm.data_mut();
        let color = [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255];
        for ch in s.chars() {
            let (m, masks) = font.rasterize(ch, size);
            let px = pen.round() as i32 + m.xmin;
            let py = baseline - m.ymin - m.height as i32;
            for row in 0..m.height as i32 {
                let v = py + row;
                if v < 0 || v >= h {
                    continue;
                }
                for col in 0..m.width as i32 {
                    let u = px + col;
                    if u < 0 || u >= w {
                        continue;
                    }
                    let a = masks[(row as usize) * m.width + col as usize] as u32;
                    if a == 0 {
                        continue;
                    }
                    let start = ((v * w + u) * 4) as usize;
                    for k in 0..4 {
                        let dest = &mut data[start + k];
                        *dest =
                            ((color[k] as u32 * a + *dest as u32 * (255 - a) + 127) / 255) as u8;
                    }
                }
            }
            pen += m.advance_width;
        }
    }
    pub fn center(&mut self, x: f32, y: f32, size: f32, s: &str, c: u32, bold: bool, max: f32) {
        self.text(x, y, size, s, c, bold, true, max)
    }
    pub fn left(&mut self, x: f32, y: f32, size: f32, s: &str, c: u32, bold: bool, max: f32) {
        self.text(x, y, size, s, c, bold, false, max)
    }
    pub fn arrow(&mut self, x: f32, y: f32, dir: f32, c: u32) {
        self.line(
            &[
                (x - 2.5 * dir, y - 5.),
                (x + 2.5 * dir, y),
                (x - 2.5 * dir, y + 5.),
            ],
            2.,
            self.theme.ink(c),
            255,
        )
    }
    pub fn gauge(&mut self, cx: f32, cy: f32, z: Zone, fill: f32, kind: Kind) {
        let col = zone_color(z);
        let r = 31.0;
        let (track, alpha) = match self.theme {
            Theme::Dark => (DARK_TRACK, 63),
            Theme::Light => (LIGHT_TRACK, 255),
        };
        let track_paint = self.gauge_paint(track, alpha);
        self.pm.stroke_path(
            &PathBuilder::from_circle(cx, cy, r).unwrap(),
            &track_paint,
            &stroke_style(7.4),
            self.tx,
            None,
        );
        if z != Zone::Missing && fill > 0. {
            let sweep = fill * std::f32::consts::TAU;
            let count = (sweep * 20.).ceil().max(3.) as usize;
            let mut p = PathBuilder::new();
            p.move_to(cx, cy - r);
            for i in 1..=count {
                let a = sweep * i as f32 / count as f32;
                p.line_to(cx + r * a.sin(), cy - r * a.cos());
            }
            let arc = p.finish().unwrap();
            self.stroke(&arc, 9.7, col, 25);
            self.stroke(&arc, 7.4, col, 255);
            let end = (cx + r * sweep.sin(), cy - r * sweep.cos());
            self.dot(end.0, end.1, 2.1, 0xffffff, 77);
        }
        self.icon(kind, cx, cy, if z == Zone::Missing { GRAY } else { WHITE });
    }
    fn icon(&mut self, k: Kind, x: f32, y: f32, c: u32) {
        let c = self.theme.ink(c);
        let detail = |b: &mut Self, x, y, w, h, r, a| {
            b.fill(&round(x, y, w, h, r), &b.gauge_paint(c, a));
        };
        let l = |b: &mut Self, x1: f32, y1: f32, x2: f32, y2: f32| {
            b.line(&[(x + x1, y + y1), (x + x2, y + y2)], 1.9, c, 255)
        };
        let outline = |b: &mut Self, a: f32, d: f32, w: f32, h: f32, r: f32| {
            b.stroke(&round(x + a, y + d, w, h, r), 2., c, 255)
        };
        match k {
            Kind::Cpu => {
                outline(self, -10., -10., 20., 20., 3.7);
                detail(self, x - 5.3, y - 5.3, 10.6, 10.6, 1.8, 229);
                for i in [-6., -2., 2., 6.] {
                    for f in [-1., 1.] {
                        l(self, i, f * 10., i, f * 13.4);
                        l(self, f * 10., i, f * 13.4, i);
                    }
                }
            }
            Kind::Gpu => {
                outline(self, -14., -9., 28., 17., 2.8);
                l(self, -15., -12., -15., 11.);
                l(self, -17., -12., -15., -12.);
                l(self, -7., 11., 4., 11.);
                l(self, 7.5, 11., 9.5, 11.);
                for dx in [-6.4, 6.4] {
                    self.stroke(
                        &PathBuilder::from_circle(x + dx, y - 0.5, 4.7).unwrap(),
                        1.7,
                        c,
                        255,
                    );
                    self.dot(x + dx, y - 0.5, 1.35, c, 255);
                    for i in 0..3 {
                        let a = i as f32 * std::f32::consts::TAU / 3.;
                        let blade = line_path(&[
                            (x + dx + 1.4 * a.cos(), y - 0.5 + 1.4 * a.sin()),
                            (
                                x + dx + 3.9 * (a + 0.65).cos(),
                                y - 0.5 + 3.9 * (a + 0.65).sin(),
                            ),
                        ]);
                        let paint = self.gauge_paint(c, 230);
                        self.pm
                            .stroke_path(&blade, &paint, &stroke_style(1.2), self.tx, None);
                    }
                }
            }
            Kind::Board => {
                outline(self, -12., -13., 24., 26., 2.8);
                outline(self, -7.7, -8.6, 9.2, 9.2, 1.4);
                for i in [5.1, 8.2] {
                    l(self, i, -8.5, i, 2.)
                }
                for j in [5., 8.5] {
                    l(self, -7.6, j, 0.5, j)
                }
                detail(self, x + 4., y + 5., 4.7, 4.6, 1., 248);
                l(self, -14.4, -7., -14.4, -1.);
            }
            Kind::Nvme => {
                outline(self, -15., -6.8, 27., 13.6, 2.);
                detail(self, x - 11., y - 3.8, 7.5, 7.6, 1., 251);
                detail(self, x - 1., y - 3.8, 7.5, 7.6, 1., 251);
                for j in [-4.3, -1.4, 1.6, 4.4] {
                    l(self, 12., j, 15., j)
                }
                self.dot(x - 14., y, 1.9, c, 255)
            }
            Kind::Hdd => {
                outline(self, -10.7, -13.6, 21.4, 27.2, 3.8);
                self.stroke(
                    &PathBuilder::from_circle(x, y - 3., 6.7).unwrap(),
                    1.9,
                    c,
                    255,
                );
                self.dot(x, y - 3., 1.6, c, 255);
                l(self, 6.6, 8.1, 2.4, 1.);
                self.dot(x + 6.6, y + 8.1, 2.2, c, 255);
                l(self, -6., 9., -3., 9.);
            }
            Kind::Ssd | Kind::Disk => {
                outline(self, -12., -10., 24., 20., 3.);
                l(self, -11., 2., 11., 2.);
                self.dot(x + 7.5, y + 6., 1.35, c, 255);
                l(self, -7.5, 6., -3., 6.);
                for i in [-6.5, 0., 6.5] {
                    detail(self, x + i - 2.1, y - 6.2, 4.2, 4.8, 0.7, 235);
                }
            }
        }
    }
}
