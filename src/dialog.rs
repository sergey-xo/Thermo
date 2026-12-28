//! Drawing and hit testing use the same coordinates, independent of widget theme and zoom.
use crate::paint::{Canvas, Fonts};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

pub const PAWN_URL: &str = "https://pawnio.eu/";
const PAWN_LABEL: &str = "драйвер PawnIO";
const VERSION: &str = concat!("Thermo ", env!("CARGO_PKG_VERSION"));
const ABOUT: &str = "Windows x64   ·   Rust   ·   LibreHardwareMonitor 0.9.6

Нажмите на кольцо, чтобы выбрать датчик
и настроить пороги. Esc закрывает настройки.
Для перемещения зажмите левую кнопку мыши.
Правая кнопка открывает меню.

В режиме «Авто» Thermo показывает Hot Spot.
Если его нет, берётся максимальная температура
устройства. Прочерк означает, что данных нет.

Для некоторых датчиков нужны права
администратора и подписанный драйвер PawnIO.
Подробнее — в README.txt.";

const BG: u32 = 0x191a1c;
const INK: u32 = 0xdfe1e5;
const BLUE: u32 = 0x548af7;
const LINK: u32 = 0x78a9ff;
const FONT: f32 = 14.5;
const X: f32 = 128.;
pub const HEADER: f32 = 56.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Content {
    About,
    Error(&'static str),
}
impl Content {
    pub fn title(self) -> &'static str {
        match self {
            Self::About => "О программе Thermo",
            Self::Error(_) => "Thermo",
        }
    }
    fn heading(self) -> &'static str {
        match self {
            Self::About => VERSION,
            Self::Error(_) => "Ошибка",
        }
    }
    fn body(self) -> &'static str {
        match self {
            Self::About => ABOUT,
            Self::Error(s) => s,
        }
    }
    pub fn copy_text(self) -> String {
        let body = match self {
            Self::About => ABOUT.replace(PAWN_LABEL, &format!("{PAWN_LABEL} ({PAWN_URL})")),
            Self::Error(s) => s.into(),
        };
        format!("{VERSION}\r\n\r\n{}", body.replace('\n', "\r\n"))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Copy,
    Close,
    Cross,
    Pawn,
}
use Control::*;

#[derive(Clone, Copy)]
struct Rect(f32, f32, f32, f32);
impl Rect {
    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.0 && x < self.0 + self.2 && y >= self.1 && y < self.1 + self.3
    }
}
fn width(fonts: &Fonts, text: &str) -> f32 {
    text.chars()
        .map(|ch| fonts.normal.metrics(ch, FONT).advance_width)
        .sum()
}

pub struct Dialog {
    pub content: Content,
    pub w: f32,
    pub h: f32,
    icon: Option<Pixmap>,
    lines: Vec<(f32, &'static str)>,
    link: Option<Rect>,
    pub hover: Option<Control>,
    pub pressed: Option<Control>,
    pub focus: Control,
    pub notice: &'static str,
}

impl Dialog {
    pub fn new(content: Content, fonts: &Fonts) -> Self {
        let about = content == Content::About;
        let w = if about { 552. } else { 496. };
        let mut y: f32 = if about { 137. } else { 118. };
        let mut lines = vec![];
        let mut link = None;
        for mut text in content.body().lines() {
            if text.is_empty() {
                y += 16.;
                continue;
            }
            // In About the line breaks are intentional and the link stays together.
            while !about && width(fonts, text) > w - X - 27. {
                let Some(i) = text
                    .rmatch_indices(' ')
                    .map(|p| p.0)
                    .find(|&i| width(fonts, &text[..i]) <= w - X - 27.)
                else {
                    break;
                };
                lines.push((y, &text[..i]));
                text = &text[i + 1..];
                y += 21.;
            }
            if about {
                if let Some((before, _)) = text.split_once(PAWN_LABEL) {
                    link = Some(Rect(
                        X + width(fonts, before),
                        y - 15.,
                        width(fonts, PAWN_LABEL),
                        20.,
                    ));
                }
            }
            lines.push((y, text));
            y += 20.;
        }
        // Thermo's icon resource contains a single PNG-backed ICO entry.
        let ico = include_bytes!("../assets/thermo.ico");
        let offset = u32::from_le_bytes(ico[18..22].try_into().unwrap()) as usize;
        let icon = ico.get(offset..).and_then(|b| Pixmap::decode_png(b).ok());
        Self {
            content,
            w,
            h: (y + 79.).max(236.),
            icon,
            lines,
            link,
            hover: None,
            pressed: None,
            focus: if about { Copy } else { Close },
            notice: "",
        }
    }
    fn rect(&self, id: Control) -> Option<Rect> {
        Some(match id {
            Cross => Rect(self.w - 44., 5., 42., 42.),
            Close => Rect(self.w - 113., self.h - 53., 92., 35.),
            Copy => Rect(self.w - 332., self.h - 53., 204., 35.),
            Pawn => return self.link,
        })
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Control> {
        [Cross, Copy, Close, Pawn]
            .into_iter()
            .find(|&id| self.rect(id).is_some_and(|r| r.contains(x, y)))
    }
    pub fn press(&mut self, id: Control) {
        self.pressed = Some(id);
        self.hover = Some(id);
        if id != Cross {
            self.focus = id;
        }
    }
    pub fn release(&mut self, hit: Option<Control>) -> Option<Control> {
        self.hover = hit;
        self.pressed.take().filter(|&id| Some(id) == hit)
    }
    pub fn tab(&mut self, reverse: bool) {
        let order: &[Control] = if self.link.is_some() {
            &[Copy, Close, Pawn]
        } else {
            &[Close, Copy]
        };
        let i = order.iter().position(|&id| id == self.focus).unwrap_or(0);
        self.focus = order[(i + if reverse { order.len() - 1 } else { 1 }) % order.len()];
    }
    fn button(&self, c: &mut Canvas, id: Control, label: &str) {
        let Rect(x, y, w, h) = self.rect(id).unwrap();
        let active = self.hover == Some(id);
        let down = active && self.pressed == Some(id);
        if self.focus == id {
            c.rect(x - 3., y - 3., w + 6., h + 6., 8., BLUE, 255);
            c.rect(x - 1., y - 1., w + 2., h + 2., 6., BG, 255);
        }
        if id == Copy {
            let fill = if down {
                0x2e55a3
            } else if active {
                0x467ff2
            } else {
                0x3574e6
            };
            c.rect(x, y, w, h, 5., fill, 255);
        } else {
            c.rect(
                x,
                y,
                w,
                h,
                5.,
                if active { 0x70747c } else { 0x494b50 },
                255,
            );
            let fill = if down {
                0x393b40
            } else if active {
                0x2b2d30
            } else {
                0x1e1f22
            };
            c.rect(x + 1., y + 1., w - 2., h - 2., 4., fill, 255);
        }
        c.center(
            x + w / 2.,
            y + 23.,
            15.,
            label,
            if id == Copy { 0xffffff } else { INK },
            false,
            w - 12.,
        );
    }
    pub fn render(&self, fonts: &Fonts, scale: f32) -> Pixmap {
        let (w, h) = (self.w, self.h);
        let mut c = Canvas::new(w, h, scale, fonts);
        c.rect(0., 0., w, h, 0., 0x34363a, 255);
        c.rect(1., 1., w - 2., h - 2., 0., BG, 255);
        let about = self.content == Content::About;
        if let Some(icon) = &self.icon {
            let paint = PixmapPaint {
                quality: FilterQuality::Bicubic,
                ..Default::default()
            };
            let (top, size) = if about { (82., 76.) } else { (64., 68.) };
            for (x, y, side) in [(12., 16., 20.), (24., top, size)] {
                let k = side * scale / icon.width() as f32;
                c.pm.draw_pixmap(
                    0,
                    0,
                    icon.as_ref(),
                    &paint,
                    Transform::from_row(k, 0., 0., k, x * scale, y * scale),
                    None,
                );
            }
        }
        c.left(46., 32., 15., self.content.title(), INK, false, w - 100.);
        if self.hover == Some(Cross) {
            c.rect(
                w - 44.,
                5.,
                42.,
                42.,
                4.,
                if self.pressed == Some(Cross) {
                    0xaa2635
                } else {
                    0xc42b3b
                },
                255,
            );
        }
        for d in [5.5, -5.5] {
            c.line(
                &[(w - 23. - d, 20.5), (w - 23. + d, 31.5)],
                1.2,
                0xf2f2f2,
                255,
            );
        }
        c.left(
            X,
            if about { 106. } else { 87. },
            20.,
            self.content.heading(),
            INK,
            true,
            w - X - 20.,
        );
        for &(y, text) in &self.lines {
            if let (Some(Rect(x, _, lw, _)), Some((before, after))) =
                (self.link, text.split_once(PAWN_LABEL))
            {
                c.left(X, y, FONT, before, INK, false, w - X);
                c.left(x, y, FONT, PAWN_LABEL, LINK, false, lw + 2.);
                c.left(x + lw, y, FONT, after, INK, false, w - x - lw);
                if self.hover == Some(Pawn) || self.focus == Pawn {
                    c.line(&[(x, y + 3.), (x + lw, y + 3.)], 1., LINK, 255);
                }
            } else {
                c.left(X, y, FONT, text, INK, false, w - X - 22.);
            }
        }
        c.left(23., h - 73., 13., self.notice, 0xff9797, false, w - 46.);
        self.button(&mut c, Copy, "Скопировать и закрыть");
        self.button(&mut c, Close, "Закрыть");
        c.pm
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ERROR: &str =
        "Снимок сохранён в папке настроек Thermo. Открыть его автоматически не удалось.";

    #[test]
    fn about_text_and_clipboard_include_pawnio() {
        assert_eq!(PAWN_URL, "https://pawnio.eu/");
        assert_eq!(ABOUT.matches(PAWN_LABEL).count(), 1);
        let text = Content::About.copy_text();
        assert!(text.starts_with(VERSION));
        assert!(text.contains("драйвер PawnIO (https://pawnio.eu/)"));
        assert!(!text.replace("\r\n", "").contains('\n'));
        assert_eq!(
            Content::Error(ERROR).copy_text(),
            format!("{VERSION}\r\n\r\n{ERROR}")
        );
    }

    #[test]
    fn only_the_pawnio_phrase_is_clickable() {
        let fonts = Fonts::load();
        let mut d = Dialog::new(Content::About, &fonts);
        let Rect(x, y, w, h) = d.link.unwrap();
        assert_eq!(d.hit(x - 2., y + 6.), None);
        assert_eq!(d.hit(x + w + 1., y + 6.), None);
        assert_eq!(d.hit(x + 5., y + h + 1.), None);
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let at_pixel = |n: f32| (n * scale).round() / scale;
            for dx in [1., w / 2., w - 1.] {
                let hit = d.hit(at_pixel(x + dx), at_pixel(y + 8.));
                assert_eq!(hit, Some(Pawn));
                d.press(hit.unwrap());
                assert_eq!(d.release(hit), Some(Pawn));
                assert_eq!(d.release(hit), None);
            }
        }
        d.press(Pawn);
        assert_eq!(d.release(Some(Copy)), None);
        d.press(Close);
        assert_eq!(d.release(Some(Pawn)), None);
    }

    #[test]
    fn tab_order_skips_invisible_controls() {
        let fonts = Fonts::load();
        let mut d = Dialog::new(Content::About, &fonts);
        assert_eq!(d.focus, Copy);
        d.tab(true);
        assert_eq!(d.focus, Pawn);
        d.tab(false);
        assert_eq!(d.focus, Copy);
        d.tab(false);
        assert_eq!(d.focus, Close);
        let mut e = Dialog::new(Content::Error(ERROR), &fonts);
        assert!(e.link.is_none());
        assert_eq!(e.focus, Close);
        e.tab(false);
        assert_eq!(e.focus, Copy);
        e.tab(false);
        assert_eq!(e.focus, Close);
    }

    #[test]
    fn both_dialogs_fit_and_stay_dark_at_desktop_dpis() {
        let fonts = Fonts::load();
        for content in [Content::About, Content::Error(ERROR)] {
            let d = Dialog::new(content, &fonts);
            assert!(d.icon.is_some());
            for &(y, text) in &d.lines {
                assert!(width(&fonts, text) <= d.w - X - 22., "{text}");
                assert!(y > HEADER && y < d.h - 85.);
            }
            for id in [Close, Copy, Cross] {
                let Rect(x, y, w, h) = d.rect(id).unwrap();
                assert_eq!(d.hit(x + w / 2., y + h / 2.), Some(id));
            }
            for s in [1., 1.25, 1.5, 2.] {
                let frame = d.render(&fonts, s);
                assert_eq!(frame.width(), (d.w * s).ceil() as u32);
                assert_eq!(frame.height(), (d.h * s).ceil() as u32);
                let bg = frame.pixel(7, 7).unwrap();
                assert_eq!(
                    (bg.red(), bg.green(), bg.blue(), bg.alpha()),
                    (25, 26, 28, 255)
                );
                if content == Content::About {
                    let Rect(x, y, w, h) = d.link.unwrap();
                    assert!(
                        ((y * s) as u32..((y + h) * s) as u32).any(|py| ((x * s) as u32
                            ..((x + w) * s) as u32)
                            .any(|px| {
                                let p = frame.pixel(px, py).unwrap();
                                p.blue() > 200 && p.red() < 150
                            }))
                    );
                }
            }
        }
    }
}
