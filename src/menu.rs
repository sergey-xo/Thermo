// The widget and tray use the same commands and the same dark menu surface.
// Geometry is in monitor DIPs. Only the Win32 adapter deals in screen pixels.
use crate::{
    model::{Blur, Theme, MAX_TRANSPARENCY, TRANSPARENCY_STEP},
    paint::{Canvas, Fonts},
    view::{State, Status},
};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

pub const TRANSPARENCY_MENU: i32 = 600;
pub const BLUR_MENU: i32 = 700;
pub const BLUR_END: i32 = BLUR_MENU + Blur::LEVELS.len() as i32 - 1;
pub const TRANSPARENCY_END: i32 = TRANSPARENCY_MENU + MAX_TRANSPARENCY as i32;
pub const DEVICE_MENU: i32 = 1000;
const BG: u32 = 0x252629;
const OUTLINE: u32 = 0x414348;
const DIVIDER: u32 = 0x393b40;
const SELECT: u32 = 0x2d456f;
const TEXT: u32 = 0xdfe1e5;
const DIM: u32 = 0x94979f;
const DISABLED: u32 = 0x81848c;
const GLYPH: u32 = 0xbfc3c9;
const ROW: f32 = 27.;
const GAP: f32 = 9.;
const PAD: f32 = 6.;
const SCROLL: f32 = 16.;
const SHADOW: f32 = 6.;
const OPEN_DELAY: Duration = Duration::from_millis(55);
const AIM_GRACE: Duration = Duration::from_millis(90);
const CHOICE_WIDTH: f32 = 116.;
const APPEARANCE_WIDTH: f32 = 262.;
const SIZE: f32 = 13.5;
const LEFT: f32 = 37.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Icon {
    None,
    Check,
    Settings,
    Screen,
    Appearance,
    Theme,
    Transparency,
    Blur,
    Zoom,
    Grid,
    Clock,
    Refresh,
    Target,
    Temp,
    Folder,
    Info,
    Exit,
}

#[derive(Clone)]
struct Item {
    id: i32,
    text: String,
    icon: Icon,
    enabled: bool,
    separator: bool,
    children: Vec<Item>,
}
impl Item {
    fn new(id: i32, text: impl Into<String>, icon: Icon) -> Self {
        Self {
            id,
            text: text.into(),
            icon,
            enabled: true,
            separator: false,
            children: vec![],
        }
    }
    fn check(id: i32, text: impl Into<String>, checked: bool) -> Self {
        Self::new(id, text, if checked { Icon::Check } else { Icon::None })
    }
    fn sub(text: &str, icon: Icon, children: Vec<Item>) -> Self {
        Self {
            children,
            ..Self::new(0, text, icon)
        }
    }
    fn separated(mut self) -> Self {
        self.separator = true;
        self
    }
    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

fn commands(st: &State) -> Vec<Item> {
    let c = &st.cfg;
    let mut settings = vec![];
    let mut visibility = vec![];
    let selected = st.index();
    for (i, d) in st.available() {
        let name = format!("{}   ·   {}", d.label, d.model);
        let visible = !c.hidden_devices.contains(&d.key);
        let id = DEVICE_MENU + 2 * i as i32;
        if visible {
            settings.push(Item::check(id, &name, selected == Some(i)));
        }
        visibility.push(Item::check(id + 1, name, visible));
    }
    if visibility.is_empty() {
        let msg = match st.status {
            Status::Scanning => "Поиск датчиков…",
            Status::Lost => "Нет связи с датчиками",
            _ => "Нет доступных датчиков",
        };
        visibility.push(Item::new(0, msg, Icon::None).enabled(false));
    }
    let edit = !c.read_only && !settings.is_empty();
    let mut items = vec![
        Item::sub("Настроить устройство", Icon::Settings, settings).enabled(edit),
        Item::sub("Устройства в виджете", Icon::Screen, visibility),
        Item::check(12, "Только просмотр", c.read_only),
        Item::check(1, "Поверх всех окон", c.top).separated(),
        Item::check(9, "Заблокировать перемещение", c.locked),
        Item::check(2, "Подписи устройств", c.names),
        Item::sub(
            "Оформление",
            Icon::Appearance,
            vec![
                Item::sub(
                    "Тема",
                    Icon::Theme,
                    vec![
                        Item::check(10, "Тёмная", c.theme == Theme::Dark),
                        Item::check(11, "Светлая", c.theme == Theme::Light),
                    ],
                ),
                Item::sub(
                    "Прозрачность заднего фона",
                    Icon::Transparency,
                    (0..=MAX_TRANSPARENCY)
                        .step_by(TRANSPARENCY_STEP as usize)
                        .map(|v| {
                            Item::check(
                                TRANSPARENCY_MENU + v as i32,
                                format!("{v}%"),
                                c.background_transparency == v,
                            )
                        })
                        .collect(),
                ),
                Item::sub(
                    "Размытие фона",
                    Icon::Blur,
                    Blur::LEVELS
                        .into_iter()
                        .enumerate()
                        .map(|(index, level)| {
                            let label = match level {
                                Blur::Off => "Выкл.",
                                Blur::Soft => "Слабое",
                                Blur::Medium => "Среднее",
                                Blur::Strong => "Сильное",
                            };
                            Item::check(BLUR_MENU + index as i32, label, c.blur == level)
                        })
                        .collect(),
                ),
            ],
        )
        .separated(),
        Item::sub(
            "Масштаб",
            Icon::Zoom,
            [65, 75, 85, 100, 115, 125, 150, 175, 200]
                .into_iter()
                .map(|s| Item::check(100 + s, format!("{s}%"), c.scale == s as u32))
                .collect(),
        ),
        Item::sub(
            "Устройств в строке",
            Icon::Grid,
            (2..=8)
                .map(|n| Item::check(400 + n, n.to_string(), c.columns == n as usize))
                .collect(),
        ),
    ];
    if st.status != Status::Demo {
        items.push(Item::sub(
            "Интервал опроса",
            Icon::Clock,
            [1, 2, 5, 10]
                .into_iter()
                .map(|t| Item::check(500 + t, format!("{t} с"), c.seconds == t as u32))
                .collect(),
        ));
        items.push(Item::new(3, "Обновить список датчиков", Icon::Refresh));
    }
    items.extend([
        Item::new(4, "В центр экрана", Icon::Target)
            .enabled(c.can_center())
            .separated(),
        Item::new(8, "Показать все температуры", Icon::Temp),
        Item::new(5, "Папка настроек и журнала", Icon::Folder),
        Item::new(6, "О программе", Icon::Info).separated(),
        Item::new(7, "Выход", Icon::Exit),
    ]);
    items
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Outside,
    Pad(usize),
    Row(usize, usize),
    Scroll(usize, i32),
}

struct Pane {
    items: Vec<Item>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hot: Option<usize>,
    first: usize,
    count: usize,
    base: Option<Pixmap>,
    recent: Option<(usize, usize, Box<Pane>)>,
}
impl Pane {
    fn new(items: Vec<Item>, fonts: &Fonts, min_w: f32, max_w: f32, max_h: f32) -> Self {
        let mut width = min_w;
        let mut gaps = 0.;
        for item in &items {
            let text: f32 = item
                .text
                .chars()
                .map(|ch| fonts.normal.metrics(ch, SIZE).advance_width)
                .sum();
            let right = if item.id == 3 {
                46.
            } else if item.id == 0 {
                36.
            } else {
                20.
            };
            width = width.max(LEFT + text.ceil() + right);
            if item.separator {
                gaps += GAP;
            }
        }
        let fixed = 2. * PAD + gaps;
        let count = if fixed + ROW * items.len() as f32 > max_h {
            (((max_h - fixed - 2. * SCROLL) / ROW).floor() as usize).max(1)
        } else {
            items.len()
        };
        let h = fixed + ROW * count as f32 + if count < items.len() { 2. * SCROLL } else { 0. };
        Self {
            items,
            x: 0.,
            y: 0.,
            w: width.min(max_w).floor(),
            h,
            hot: None,
            first: 0,
            count,
            base: None,
            recent: None,
        }
    }
    fn scrolls(&self) -> bool {
        self.count < self.items.len()
    }
    fn rows(&self) -> impl Iterator<Item = (usize, &Item, f32)> {
        let mut y = self.y + PAD + if self.scrolls() { SCROLL } else { 0. };
        self.items
            .iter()
            .enumerate()
            .skip(self.first)
            .take(self.count)
            .map(move |(i, item)| {
                if item.separator && i != self.first {
                    y += GAP;
                }
                let top = y;
                y += ROW;
                (i, item, top)
            })
    }
    fn hit(&self, x: f32, y: f32, depth: usize) -> Hit {
        if x < self.x || x >= self.x + self.w || y < self.y || y >= self.y + self.h {
            return Hit::Outside;
        }
        if self.scrolls() {
            if y < self.y + PAD + SCROLL {
                return Hit::Scroll(depth, -1);
            }
            if y >= self.y + self.h - PAD - SCROLL {
                return Hit::Scroll(depth, 1);
            }
        }
        for (i, _, top) in self.rows() {
            if y >= top && y < top + ROW {
                return Hit::Row(depth, i);
            }
        }
        Hit::Pad(depth)
    }
    fn scroll(&mut self, delta: i32) -> bool {
        let next = self
            .first
            .saturating_add_signed(delta as isize)
            .min(self.items.len() - self.count);
        if next == self.first {
            return false;
        }
        self.hot = None;
        self.base = None;
        self.first = next;
        true
    }
    fn step(&mut self, dir: i32) {
        let len = self.items.len() as i32;
        let mut n = self
            .hot
            .map(|v| v as i32)
            .unwrap_or(if dir > 0 { -1 } else { 0 });
        for _ in 0..len {
            n = (n + dir).rem_euclid(len);
            let i = n as usize;
            if self.items[i].enabled {
                self.hot = Some(i);
                let first = self.first.min(i).max((i + 1).saturating_sub(self.count));
                if first != self.first {
                    self.base = None;
                    self.first = first;
                }
                break;
            }
        }
    }
}

#[derive(Clone, Copy)]
pub enum Key {
    Up,
    Down,
    Home,
    End,
    Left,
    Right,
    Enter,
    Escape,
}
pub struct Menu {
    panes: Vec<Pane>,
    width: f32,
    height: f32,
    scale: f32,
    pointer: [i32; 2],
    pending: Option<(Hit, Instant)>,
    pub dirty: bool,
}
impl Menu {
    pub fn new(st: &State, fonts: &Fonts, work: [i32; 2], point: [i32; 2], dpi: f32) -> Self {
        let scale = dpi
            .min(work[0] as f32 / (272. + APPEARANCE_WIDTH + CHOICE_WIDTH + 2. * SHADOW + 1.))
            .min(work[1] as f32 / 190.)
            .max(0.1);
        let width = (work[0] as f32 / scale).floor();
        let height = (work[1] as f32 / scale).floor();
        let mut root = Pane::new(
            commands(st),
            fonts,
            272.,
            width - 2. * SHADOW,
            height - 2. * SHADOW,
        );
        let x = point[0] as f32 / scale;
        let y = point[1] as f32 / scale;
        root.x = (if x + root.w + SHADOW > width {
            x - root.w
        } else {
            x
        })
        .round()
        .clamp(SHADOW, width - root.w - SHADOW);
        // Make room for the whole cascade before it opens. The pointer
        // should stay over the root when space on both sides is limited.
        for reserve in [APPEARANCE_WIDTH + CHOICE_WIDTH, APPEARANCE_WIDTH] {
            let right_start = width - SHADOW - root.w - reserve;
            let left_start = SHADOW + reserve;
            if root.x <= right_start || root.x >= left_start {
                break;
            }
            if x <= right_start + root.w && right_start >= SHADOW {
                root.x = right_start;
                break;
            }
            if x >= left_start && left_start + root.w <= width - SHADOW {
                root.x = left_start;
                break;
            }
        }
        root.y = y.round().clamp(SHADOW, height - root.h - SHADOW);
        Self {
            panes: vec![root],
            width,
            height,
            scale,
            pointer: point,
            pending: None,
            dirty: true,
        }
    }
    fn hit(&self, p: [i32; 2]) -> Hit {
        let (x, y) = (p[0] as f32 / self.scale, p[1] as f32 / self.scale);
        // A submenu can cover part of its grandparent near the monitor edge.
        for (depth, pane) in self.panes.iter().enumerate().rev() {
            let hit = pane.hit(x, y, depth);
            if hit != Hit::Outside {
                return hit;
            }
        }
        Hit::Outside
    }
    pub fn depth(&self) -> usize {
        self.panes.len() - 1
    }
    fn active(&mut self) -> &mut Pane {
        self.panes.last_mut().unwrap()
    }
    fn close_after(&mut self, depth: usize) {
        while self.depth() > depth {
            let mut closed = self.panes.pop().unwrap();
            let parent = self.active();
            if let Some(i) = parent.hot {
                if closed.first == 0 {
                    closed.hot = None;
                    parent.recent = Some((i, parent.first, Box::new(closed)));
                }
            }
            self.dirty = true;
        }
    }
    fn open(&mut self, fonts: &Fonts, keyboard: bool) {
        let depth = self.depth();
        let prefer_right = depth == 0 || self.panes[depth].x > self.panes[depth - 1].x;
        let parent = &mut self.panes[depth];
        let Some(i) = parent.hot else { return };
        let item = &parent.items[i];
        if !item.enabled || item.children.is_empty() {
            return;
        }
        let Some((_, _, top)) = parent.rows().find(|(idx, _, _)| *idx == i) else {
            return;
        };
        let mut pane = match parent.recent.take() {
            Some((idx, first, pane)) if idx == i && first == parent.first => *pane,
            _ => {
                let mut pane = Pane::new(
                    item.children.clone(),
                    fonts,
                    if depth == 0 { 132. } else { CHOICE_WIDTH },
                    490.,
                    self.height - 2. * SHADOW,
                );
                let left = parent.x - SHADOW;
                let right = self.width - SHADOW - parent.x - parent.w;
                let reserve = if item.children.iter().any(|c| !c.children.is_empty()) {
                    CHOICE_WIDTH
                } else {
                    0.
                };
                // Leave room for the next flyout when there is a choice.
                let on_right = if right >= pane.w + reserve && left >= pane.w + reserve {
                    prefer_right
                } else if right >= pane.w + reserve {
                    true
                } else if left >= pane.w + reserve {
                    false
                } else {
                    right >= left
                };
                if on_right {
                    pane.w = pane.w.min(right);
                    pane.x = parent.x + parent.w;
                } else {
                    pane.w = pane.w.min(left);
                    pane.x = parent.x - pane.w;
                }
                pane.y = (top - PAD).clamp(SHADOW, self.height - SHADOW - pane.h);
                pane
            }
        };
        if keyboard {
            pane.step(1);
        }
        self.panes.push(pane);
        self.dirty = true;
    }
    fn focus_row(&mut self, depth: usize, i: usize) {
        let pane = &self.panes[depth];
        let hot = pane.items[i].enabled.then_some(i);
        if pane.hot != hot {
            self.close_after(depth);
            self.panes[depth].hot = hot;
            self.dirty = true;
        } else if self.depth() > depth {
            // Back on the original opener: retain its child, clear deeper levels.
            self.close_after(depth + 1);
            self.dirty |= self.panes[depth + 1].hot.take().is_some();
        }
    }
    fn clear_at(&mut self, depth: usize) {
        self.close_after(depth);
        self.dirty |= self.panes[depth].hot.take().is_some();
    }
    fn aiming_at_child(&self, depth: usize, to: [i32; 2]) -> bool {
        let Some(sub) = self.panes.get(depth + 1) else {
            return false;
        };
        let (edge, direction) = if sub.x > self.panes[depth].x {
            (sub.x, 1.)
        } else {
            (sub.x + sub.w, -1.)
        };
        let [x, y] = self.pointer.map(|v| v as f32);
        let distance = (edge * self.scale - x) * direction;
        let dx = (to[0] as f32 - x) * direction;
        let dy = to[1] as f32 - y;
        if dx <= 0. || dx > distance || dx < dy.abs() * 0.35 {
            return false;
        }
        let projected = y + dy * distance / dx;
        projected >= (sub.y - PAD) * self.scale && projected <= (sub.y + sub.h + PAD) * self.scale
    }
    pub fn motion(&mut self, p: [i32; 2], now: Instant) {
        if self.pointer == p {
            return;
        }
        let hit = self.hit(p);
        let protect = match hit {
            Hit::Row(d, i) if self.panes[d].hot != Some(i) => self.aiming_at_child(d, p),
            Hit::Pad(d) => self.aiming_at_child(d, p),
            _ => false,
        };
        self.pointer = p;
        let previous = self.pending.take();
        if protect {
            let due = match previous {
                Some((Hit::Row(_, _) | Hit::Pad(_), due)) => due,
                _ => now + AIM_GRACE,
            };
            self.pending = Some((hit, due));
            return;
        }
        let deadline = |delay| match previous {
            Some((target, due)) if target == hit => due,
            _ => now + delay,
        };
        match hit {
            Hit::Row(d, i) => {
                self.focus_row(d, i);
                let pane = &self.panes[d];
                if d == self.depth() && pane.hot == Some(i) && !pane.items[i].children.is_empty() {
                    self.pending = Some((hit, deadline(OPEN_DELAY)));
                }
            }
            Hit::Scroll(..) => self.pending = Some((hit, deadline(Duration::from_millis(220)))),
            Hit::Pad(d) => self.clear_at(d),
            Hit::Outside => {
                if self.active().hot.take().is_some() {
                    self.dirty = true;
                }
            }
        }
    }
    pub fn tick(&mut self, now: Instant, fonts: &Fonts) {
        let Some((hit, due)) = self.pending else {
            return;
        };
        if now < due {
            return;
        }
        self.pending = None;
        match hit {
            Hit::Row(d, i) => {
                self.focus_row(d, i);
                if self.depth() == d {
                    self.open(fonts, false);
                }
            }
            Hit::Pad(d) => self.clear_at(d),
            Hit::Scroll(d, dir) => {
                if self.scroll(d, dir) {
                    self.pending = Some((hit, now + Duration::from_millis(90)));
                }
            }
            _ => {}
        }
    }
    fn scroll(&mut self, d: usize, delta: i32) -> bool {
        if self.panes[d].scroll(delta) {
            self.close_after(d);
            self.dirty = true;
            return true;
        }
        false
    }
    pub fn wheel(&mut self, p: [i32; 2], delta: i32) {
        self.pending = None;
        if let Hit::Row(d, _) | Hit::Scroll(d, _) | Hit::Pad(d) = self.hit(p) {
            self.scroll(d, delta);
        }
    }
    fn enter(&mut self, fonts: &Fonts, keyboard: bool) -> Option<i32> {
        let pane = self.active();
        let item = pane.items.get(pane.hot?)?;
        if !item.enabled {
            return None;
        }
        if item.id != 0 {
            return Some(item.id);
        }
        self.open(fonts, keyboard);
        None
    }
    pub fn outside(&self, p: [i32; 2]) -> bool {
        self.hit(p) == Hit::Outside
    }
    pub fn click(&mut self, p: [i32; 2], fonts: &Fonts) -> Option<i32> {
        self.pending = None;
        match self.hit(p) {
            Hit::Outside => return Some(0),
            Hit::Row(d, i) => {
                self.close_after(d);
                self.focus_row(d, i);
                return self.enter(fonts, false);
            }
            Hit::Scroll(d, dir) => {
                self.scroll(d, dir);
            }
            Hit::Pad(_) => {}
        }
        None
    }
    pub fn key(&mut self, key: Key, fonts: &Fonts) -> Option<i32> {
        self.pending = None;
        self.dirty = true;
        match key {
            Key::Escape if self.depth() == 0 => return Some(0),
            Key::Escape | Key::Left => self.close_after(self.depth().saturating_sub(1)),
            Key::Right => self.open(fonts, true),
            Key::Enter => return self.enter(fonts, true),
            _ => {
                let pane = self.active();
                if matches!(key, Key::Home | Key::End) {
                    pane.hot = None;
                }
                pane.step(if matches!(key, Key::Down | Key::Home) {
                    1
                } else {
                    -1
                });
            }
        }
        None
    }
    // Work in screen pixels once panes have been positioned. This prevents
    // the parent text from shifting when opening toward the left at 125% DPI.
    fn bounds(&self, depth: usize) -> [i32; 4] {
        let mut r = [i32::MAX, i32::MAX, 0, 0];
        for pane in &self.panes[..=depth] {
            let [x, y] = pane.origin(self.scale);
            r[0] = r[0].min(x);
            r[1] = r[1].min(y);
            r[2] = r[2].max(x + ((pane.w + 2. * SHADOW) * self.scale).ceil() as i32);
            r[3] = r[3].max(y + ((pane.h + 2. * SHADOW) * self.scale).ceil() as i32);
        }
        r
    }
    // A cached frame includes all ancestors with their opener highlighted,
    // and the current level without hover. Only one row changes on motion.
    fn prepare_base(&mut self, depth: usize, fonts: &Fonts) {
        if self.panes[depth].base.is_some() {
            return;
        }
        let [x, y, right, bottom] = self.bounds(depth);
        let stride = (right - x) as usize;
        let pm = Pixmap::new(stride as u32, (bottom - y) as u32).unwrap();
        let mut canvas = Canvas::from_pixmap(pm, self.scale, fonts);
        if depth > 0 {
            self.prepare_base(depth - 1, fonts);
            let parent = &self.panes[depth - 1];
            let base = parent.base.as_ref().unwrap();
            let [px, py, ..] = self.bounds(depth - 1);
            let left = (px - x) as usize;
            let rows = canvas
                .pm
                .pixels_mut()
                .chunks_exact_mut(stride)
                .skip((py - y) as usize);
            for (src, dst) in base.pixels().chunks_exact(base.width() as usize).zip(rows) {
                dst[left..left + src.len()].copy_from_slice(src);
            }
            let [ox, oy] = parent.offset(self.scale, x, y);
            parent.highlight(&mut canvas, ox, oy);
        }
        let pane = &mut self.panes[depth];
        let [ox, oy] = pane.offset(self.scale, x, y);
        pane.draw(&mut canvas, ox, oy);
        pane.base = Some(canvas.pm);
    }
    pub fn frame(&mut self, fonts: &Fonts) -> ([i32; 2], Pixmap) {
        let depth = self.depth();
        self.prepare_base(depth, fonts);
        let [x, y, ..] = self.bounds(depth);
        let pane = &self.panes[depth];
        let mut canvas =
            Canvas::from_pixmap(pane.base.as_ref().unwrap().clone(), self.scale, fonts);
        let [ox, oy] = pane.offset(self.scale, x, y);
        pane.highlight(&mut canvas, ox, oy);
        self.dirty = false;
        ([x, y], canvas.pm)
    }
}
impl Pane {
    fn origin(&self, scale: f32) -> [i32; 2] {
        [(self.x - SHADOW) * scale, (self.y - SHADOW) * scale].map(|v| v.floor() as i32)
    }
    fn offset(&self, scale: f32, x: i32, y: i32) -> [f32; 2] {
        let [px, py] = self.origin(scale);
        [
            self.x - SHADOW - (px - x) as f32 / scale,
            self.y - SHADOW - (py - y) as f32 / scale,
        ]
    }
    fn draw(&self, b: &mut Canvas, ox: f32, oy: f32) {
        let (x, y, w, h) = (self.x - ox, self.y - oy, self.w, self.h);
        b.menu_shadow(x, y, w, h);
        b.rect(x, y, w, h, 4., OUTLINE, 255);
        b.rect(x + 1., y + 1., w - 2., h - 2., 3., BG, 255);
        for (i, item, top) in self.rows() {
            let top = top - oy;
            if item.separator && i != self.first {
                b.rect(x + 12., top - 5., w - 24., 1., 0.4, DIVIDER, 255);
            }
            self.row(b, x, top, item, false);
        }
        if self.scrolls() {
            for (dy, dir, enabled) in [
                (PAD + SCROLL / 2., -1., self.first > 0),
                (
                    h - PAD - SCROLL / 2.,
                    1.,
                    self.first + self.count < self.items.len(),
                ),
            ] {
                let (u, v) = (x + w / 2., y + dy);
                b.line(
                    &[
                        (u - 4., v - 2. * dir),
                        (u, v + 2. * dir),
                        (u + 4., v - 2. * dir),
                    ],
                    1.4,
                    if enabled { TEXT } else { OUTLINE },
                    255,
                );
            }
        }
    }
    fn highlight(&self, b: &mut Canvas, ox: f32, oy: f32) {
        if let Some((_, item, top)) = self.rows().find(|(i, _, _)| Some(*i) == self.hot) {
            self.row(b, self.x - ox, top - oy, item, true);
        }
    }
    fn row(&self, b: &mut Canvas, x: f32, top: f32, item: &Item, hot: bool) {
        let w = self.w;
        let cy = top + ROW / 2.;
        if hot {
            b.rect(x + 7., top + 1., w - 14., ROW - 2., 4., SELECT, 255);
        }
        let fg = if !item.enabled {
            DISABLED
        } else if hot {
            0xf2f5fc
        } else {
            TEXT
        };
        let icon = if !item.enabled {
            DISABLED
        } else if hot {
            0xe7eeff
        } else {
            GLYPH
        };
        let right = if item.id == 3 {
            46.
        } else if item.id == 0 {
            36.
        } else {
            18.
        };
        glyph(b, item.icon, x + 21., cy, icon);
        b.left(
            x + LEFT,
            cy + 4.8,
            SIZE,
            &item.text,
            fg,
            false,
            w - LEFT - right,
        );
        if item.id == 0 && (!item.children.is_empty() || item.icon == Icon::Settings) {
            let a = x + w - 21.;
            b.line(
                &[(a - 1.6, cy - 3.7), (a + 2., cy), (a - 1.6, cy + 3.7)],
                1.2,
                icon,
                255,
            );
        }
        if item.id == 3 {
            b.center(
                x + w - 25.,
                cy + 4.5,
                12.5,
                "F5",
                if hot { TEXT } else { DIM },
                false,
                30.,
            );
        }
    }
}

// Small original outline symbols, sized in the same units as the menu text.
fn glyph(b: &mut Canvas, kind: Icon, x: f32, y: f32, color: u32) {
    use std::f32::consts::TAU;
    let line = |b: &mut Canvas, points: &[(f32, f32)]| {
        let p: Vec<_> = points.iter().map(|(u, v)| (x + u, y + v)).collect();
        b.line(&p, 1.25, color, 255)
    };
    let arc = |b: &mut Canvas, cx: f32, cy: f32, r: f32, start: f32, span: f32| {
        let p: Vec<_> = (0..=32)
            .map(|i| {
                let a = TAU * (start + span * i as f32 / 32.);
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        line(b, &p)
    };
    match kind {
        Icon::None => {}
        Icon::Check => b.line(
            &[(x - 5., y), (x - 1.6, y + 3.6), (x + 5.6, y - 4.)],
            1.9,
            0x92baff,
            255,
        ),
        Icon::Settings => {
            arc(b, 0., 0., 2., 0., 1.);
            let mut p = Vec::new();
            for i in 0..=8 {
                for (d, r) in [
                    (-0.45, 5.),
                    (-0.23, 5.),
                    (-0.17, 6.6),
                    (0.17, 6.6),
                    (0.23, 5.),
                ] {
                    let a = (i as f32 + d) * TAU / 8.;
                    p.push((r * a.cos(), r * a.sin()));
                }
            }
            line(b, &p);
        }
        Icon::Screen => {
            line(
                b,
                &[(-6.5, -5.), (6.5, -5.), (6.5, 3.), (-6.5, 3.), (-6.5, -5.)],
            );
            line(b, &[(0., 3.), (0., 5.8)]);
            line(b, &[(-3., 5.8), (3., 5.8)]);
        }
        Icon::Appearance => {
            line(
                b,
                &[
                    (-5.8, -5.7),
                    (3.4, -5.7),
                    (3.4, -1.3),
                    (-5.8, -1.3),
                    (-5.8, -5.7),
                ],
            );
            line(
                b,
                &[
                    (3.4, -3.5),
                    (5.8, -3.5),
                    (5.8, 0.6),
                    (-1.1, 1.8),
                    (-1.1, 3.),
                ],
            );
            line(
                b,
                &[(-2.2, 3.), (0., 3.), (0., 6.4), (-2.2, 6.4), (-2.2, 3.)],
            );
        }
        Icon::Blur => {
            for dx in -2..=2i32 {
                for dy in -2..=2i32 {
                    if dx * dx + dy * dy <= 5 {
                        b.dot(
                            x + dx as f32 * 2.8,
                            y + dy as f32 * 2.8,
                            1.18 - (dx + 2) as f32 * 0.18,
                            color,
                            255,
                        );
                    }
                }
            }
        }
        Icon::Transparency => {
            line(
                b,
                &[
                    (-6., -6.),
                    (2., -6.),
                    (2., -2.),
                    (-2., -2.),
                    (-2., 2.),
                    (-6., 2.),
                    (-6., -6.),
                ],
            );
            line(b, &[(-2., -2.), (6., -2.), (6., 6.), (-2., 6.), (-2., -2.)]);
            b.rect(x - 1.6, y - 1.6, 3.8, 3.8, 0.3, color, 155);
        }
        Icon::Theme => {
            arc(b, 0., 0., 6., 0., 1.);
            for n in 0..6 {
                let t = n as f32;
                let h = (31. - t * t).sqrt();
                line(b, &[(t, -h), (t, h)]);
            }
        }
        Icon::Zoom => {
            arc(b, -1.5, -1.5, 4.7, 0., 1.);
            line(b, &[(2., 2.), (6., 6.)]);
            line(b, &[(-3.4, -1.5), (0.4, -1.5)]);
            line(b, &[(-1.5, -3.4), (-1.5, 0.4)]);
        }
        Icon::Grid => {
            for u in [-5.8, 1.3] {
                for v in [-5.8, 1.3] {
                    line(
                        b,
                        &[
                            (u, v),
                            (u + 4.5, v),
                            (u + 4.5, v + 4.5),
                            (u, v + 4.5),
                            (u, v),
                        ],
                    );
                }
            }
        }
        Icon::Clock => {
            arc(b, 0., 0., 6., 0., 1.);
            line(b, &[(0., -3.8), (0., 0.), (2.7, 1.6)]);
        }
        Icon::Refresh => {
            for k in [0., 0.5] {
                arc(b, 0., 0., 5.6, k + 0.02, 0.37);
            }
            line(b, &[(-4.2, 1.), (-4.2, 4.), (-1., 4.)]);
            line(b, &[(4.2, -1.), (4.2, -4.), (1., -4.)]);
        }
        Icon::Target => {
            arc(b, 0., 0., 4.7, 0., 1.);
            for a in [-1., 1.] {
                line(b, &[(a * 3., 0.), (a * 7., 0.)]);
                line(b, &[(0., a * 3.), (0., a * 7.)]);
            }
        }
        Icon::Temp => {
            arc(b, -1., 3.2, 3., -0.15, 0.8);
            line(b, &[(-2.8, 0.9), (-2.8, -4.5)]);
            arc(b, -1., -4.5, 1.8, 0.5, 0.5);
            line(b, &[(0.8, -4.5), (0.8, 0.9)]);
            line(b, &[(3.3, -4.2), (5.4, -4.2)]);
            line(b, &[(3.3, -1.5), (4.5, -1.5)]);
            b.dot(x - 1., y + 3.2, 1.3, color, 255);
        }
        Icon::Folder => {
            line(
                b,
                &[
                    (-6.5, -4.8),
                    (-1.8, -4.8),
                    (0.2, -2.8),
                    (6.5, -2.8),
                    (6.5, 5.),
                    (-6.5, 5.),
                    (-6.5, -4.8),
                ],
            );
            line(b, &[(-6.5, -1.), (6.5, -1.)]);
        }
        Icon::Info => {
            arc(b, 0., 0., 6., 0., 1.);
            b.dot(x, y - 2.9, 0.95, color, 255);
            line(b, &[(0., -0.4), (0., 3.1)]);
        }
        Icon::Exit => {
            line(b, &[(-0.5, -6.), (-5.7, -6.), (-5.7, 6.), (-0.5, 6.)]);
            line(b, &[(-1.5, 0.), (6.3, 0.)]);
            line(b, &[(3., -3.3), (6.3, 0.), (3., 3.3)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn fonts() -> &'static Fonts {
        static FONTS: OnceLock<Fonts> = OnceLock::new();
        FONTS.get_or_init(Fonts::load)
    }
    fn live() -> State {
        let mut st = State::demo();
        st.status = Status::Live;
        st
    }
    fn row(menu: &Menu, depth: usize, index: usize) -> [i32; 2] {
        let pane = &menu.panes[depth];
        let top = pane.rows().find(|r| r.0 == index).unwrap().2;
        [
            ((pane.x + pane.w / 2.) * menu.scale) as i32,
            ((top + ROW / 2.) * menu.scale) as i32,
        ]
    }
    #[test]
    fn read_only_and_hidden_devices_keep_their_commands() {
        let mut st = live();
        st.cfg.read_only = true;
        st.cfg.locked = true;
        st.cfg.hidden_devices.insert(st.devices[0].key.clone());
        let rows = commands(&st);
        assert!(!rows[0].enabled);
        assert!(rows[1..].iter().all(|r| r.enabled));
        assert_eq!(rows[0].children[0].id, DEVICE_MENU + 2);
        assert_eq!(rows[1].children[0].id, DEVICE_MENU + 1);
        assert!(rows[1].children[0].icon == Icon::None);
        assert!(rows[1].children[1].icon == Icon::Check);
        let mut menu = Menu::new(&st, fonts(), [1600, 900], [30, 40], 1.);
        assert_eq!(menu.click(row(&menu, 0, 0), fonts()), None);
        assert!(menu.depth() == 0);
        menu.key(Key::Down, fonts());
        assert_eq!(menu.panes[0].hot, Some(1));
        menu.key(Key::Right, fonts());
        assert_eq!(menu.key(Key::Enter, fonts()), Some(DEVICE_MENU + 1));
        assert_eq!(menu.key(Key::Escape, fonts()), None);
        assert_eq!(menu.key(Key::Escape, fonts()), Some(0));
    }
    #[test]
    fn every_click_returns_the_original_command_id() {
        let st = live();
        let mut menu = Menu::new(&st, fonts(), [1920, 1080], [70, 25], 1.25);
        let ids = [0, 0, 12, 1, 9, 2, 0, 0, 0, 0, 3, 4, 8, 5, 6, 7];
        assert_eq!(menu.panes[0].items.len(), ids.len());
        for (i, id) in ids.into_iter().enumerate() {
            let p = row(&menu, 0, i);
            if id > 0 {
                assert_eq!(menu.click(p, fonts()), Some(id));
                continue;
            }
            let expected = match i {
                0 => vec![1000, 1002, 1004, 1006, 1008],
                1 => vec![1001, 1003, 1005, 1007, 1009],
                6 => {
                    for (branch, ids) in [
                        (0, vec![10, 11]),
                        (1, (600..=650).step_by(5).collect()),
                        (2, (700..=703).collect()),
                    ] {
                        for (j, id) in ids.into_iter().enumerate() {
                            assert_eq!(menu.click(p, fonts()), None);
                            assert_eq!(menu.click(row(&menu, 1, branch), fonts()), None);
                            assert_eq!(menu.click(row(&menu, 2, j), fonts()), Some(id));
                        }
                    }
                    continue;
                }
                7 => vec![165, 175, 185, 200, 215, 225, 250, 275, 300],
                8 => (402..=408).collect(),
                9 => vec![501, 502, 505, 510],
                _ => unreachable!(),
            };
            for (j, sub) in expected.into_iter().enumerate() {
                assert_eq!(menu.click(p, fonts()), None);
                assert_eq!(menu.click(row(&menu, 1, j), fonts()), Some(sub));
            }
        }
        assert_eq!(menu.click([0, 0], fonts()), Some(0));
    }
    #[test]
    fn blur_menu_is_independent_of_theme_and_read_only() {
        let mut st = live();
        st.cfg.read_only = true;
        st.cfg.background_transparency = 50;
        for theme in [Theme::Light, Theme::Dark] {
            st.cfg.theme = theme;
            for (index, blur) in Blur::LEVELS.into_iter().enumerate() {
                st.cfg.blur = blur;
                let mut m = Menu::new(&st, fonts(), [1920, 1080], [1915, 1050], 1.25);
                m.click(row(&m, 0, 6), fonts());
                assert_eq!(m.panes[1].items[2].text, "Размытие фона");
                m.click(row(&m, 1, 2), fonts());
                assert_eq!(m.panes[2].items.len(), 4);
                assert!(m.panes[2].items[index].icon == Icon::Check);
                assert_eq!(
                    m.panes[2]
                        .items
                        .iter()
                        .filter(|i| i.icon == Icon::Check)
                        .count(),
                    1
                );
                assert_eq!(
                    m.click(row(&m, 2, index), fonts()),
                    Some(BLUR_MENU + index as i32)
                );
            }
        }
    }
    #[test]
    fn appearance_keeps_its_checks_in_read_only_and_keyboard_returns_one_level() {
        let mut st = live();
        st.cfg.read_only = true;
        st.cfg.theme = Theme::Light;
        st.cfg.background_transparency = 35;
        let mut m = Menu::new(&st, fonts(), [1920, 1080], [100, 100], 1.);
        assert_eq!(m.panes[0].items[6].text, "Оформление");
        assert!(!m.panes[0].items.iter().any(|i| i.text == "Тема"));
        m.click(row(&m, 0, 6), fonts());
        assert_eq!(m.panes[1].items[0].text, "Тема");
        assert_eq!(m.panes[1].items[1].text, "Прозрачность заднего фона");
        m.key(Key::Home, fonts());
        m.key(Key::Right, fonts());
        assert_eq!(m.depth(), 2);
        assert!(m.panes[2].items[1].icon == Icon::Check);
        m.key(Key::Left, fonts());
        assert_eq!(m.depth(), 1);
        m.key(Key::Down, fonts());
        m.key(Key::Enter, fonts());
        assert_eq!(m.depth(), 2);
        assert_eq!(m.panes[2].items.len(), 11);
        for (i, item) in m.panes[2].items.iter().enumerate() {
            assert_eq!(item.text, format!("{}%", 5 * i));
            assert_eq!(item.icon == Icon::Check, i == 7);
        }
        m.key(Key::End, fonts());
        assert_eq!(m.key(Key::Enter, fonts()), Some(650));
        for depth in [1, 0] {
            assert_eq!(m.key(Key::Escape, fonts()), None);
            assert_eq!(m.depth(), depth);
        }
        assert_eq!(m.key(Key::Escape, fonts()), Some(0));
    }
    #[test]
    fn three_levels_fit_the_monitor_and_backtracking_never_waits() {
        for (size, dpi, at) in [
            ([1920, 1080], 1.25, [50, 40]),
            ([1920, 1080], 1.75, [1918, 1060]),
            ([800, 600], 1.25, [220, 300]),
            ([1280, 720], 1.5, [1260, 690]),
            ([1024, 768], 1., [480, 550]),
            ([800, 360], 1., [20, 10]),
        ] {
            let mut m = Menu::new(&live(), fonts(), size, at, dpi);
            let mut now = Instant::now();
            for (d, i) in [(0, 6), (1, 1)] {
                m.motion(row(&m, d, i), now);
                now += OPEN_DELAY;
                m.tick(now, fonts());
                assert_eq!(m.depth(), d + 1);
            }
            assert!(m.panes[1].w >= APPEARANCE_WIDTH);
            m.motion(row(&m, 2, 4), now);
            assert_eq!(m.panes[2].hot, Some(4));
            let (origin, frame) = m.frame(fonts());
            assert!(origin[0] >= 0 && origin[1] >= 0);
            assert!(origin[0] + frame.width() as i32 <= size[0]);
            assert!(origin[1] + frame.height() as i32 <= size[1]);
            m.motion(row(&m, 1, 0), now);
            assert_eq!(m.depth(), 1);
            assert_eq!(m.panes[1].hot, Some(0));
            m.tick(now + OPEN_DELAY, fonts());
            assert_eq!(m.depth(), 2);
            assert_eq!(m.panes[2].items[0].id, 10);
            m.motion(row(&m, 0, 4), now + OPEN_DELAY);
            assert_eq!(m.depth(), 0);
            assert_eq!(m.panes[0].hot, Some(4));
            assert_eq!(m.click(row(&m, 0, 6), fonts()), None);
            assert_eq!(m.click(row(&m, 1, 1), fonts()), None);
            assert_eq!(m.click(row(&m, 2, 4), fonts()), Some(620));
        }
    }
    #[test]
    fn palette_ignores_widget_theme_and_clears_old_highlights() {
        let mut st = live();
        let render = |st: &State| Menu::new(st, fonts(), [1280, 720], [40, 50], 1.);
        let mut menu = render(&st);
        let normal = menu.frame(fonts()).1;
        st.cfg.theme = Theme::Light;
        let mut light = render(&st);
        assert_eq!(light.frame(fonts()).1.data(), normal.data());
        let now = Instant::now();
        light.motion(row(&light, 0, 2), now);
        let highlighted = light.frame(fonts()).1;
        let rgb = |p: &Pixmap| {
            let c = p.pixel(21, 80).unwrap();
            (c.red() as u32) << 16 | (c.green() as u32) << 8 | c.blue() as u32
        };
        assert_eq!(rgb(&normal), BG);
        assert_eq!(rgb(&highlighted), SELECT);
        light.motion([0, 0], now);
        assert_eq!(light.frame(fonts()).1.data(), normal.data());
        for (m, idx) in [(&mut menu, 0), (&mut light, 1)] {
            m.motion(row(m, 0, 6), now);
            m.tick(now + Duration::from_millis(200), fonts());
            assert!(m.panes[1].items[0].children[idx].icon == Icon::Check);
            let image = m.frame(fonts()).1;
            assert_eq!(rgb(&image), BG);
        }
    }
    #[test]
    fn submenu_grace_period_and_monitor_bounds() {
        let st = live();
        for (size, scale) in [([1280, 720], 1.25), ([1920, 1080], 2.), ([800, 600], 1.5)] {
            let mut menu = Menu::new(&st, fonts(), size, [size[0] - 5, size[1] + 18], scale);
            let now = Instant::now();
            menu.motion(row(&menu, 0, 1), now);
            menu.tick(now + Duration::from_millis(200), fonts());
            assert!(menu.panes[1].x < menu.panes[0].x);
            let mut diagonal = row(&menu, 0, 2);
            diagonal[0] -= (70. * menu.scale) as i32;
            menu.motion(diagonal, now + Duration::from_millis(210));
            menu.motion(row(&menu, 1, 3), now + Duration::from_millis(250));
            menu.tick(now + Duration::from_millis(500), fonts());
            assert_eq!(menu.panes[0].hot, Some(1));
            let (pos, frame) = menu.frame(fonts());
            assert!(pos[0] >= 0 && pos[1] >= 0);
            assert!(pos[0] + frame.width() as i32 <= size[0]);
            assert!(pos[1] + frame.height() as i32 <= size[1]);
            assert_eq!(menu.click(row(&menu, 1, 3), fonts()), Some(1007));
        }
    }
    #[test]
    fn returning_from_either_side_follows_the_cursor_without_a_timer() {
        for at in [[25, 30], [1910, 900]] {
            let mut m = Menu::new(&live(), fonts(), [1920, 1080], at, 1.25);
            let now = Instant::now();
            m.motion(row(&m, 0, 1), now);
            m.tick(now + OPEN_DELAY, fonts());
            m.motion(row(&m, 1, 2), now + OPEN_DELAY);
            assert_eq!(m.panes[1].hot, Some(2));
            for (step, i) in [6, 7, 8, 9, 5, 4, 3, 2].into_iter().enumerate() {
                m.motion(
                    row(&m, 0, i),
                    now + OPEN_DELAY + Duration::from_millis(step as u64 + 1),
                );
                assert_eq!(m.panes[0].hot, Some(i));
                assert!(m.depth() == 0);
            }
            m.tick(now + Duration::from_secs(1), fonts());
            assert!(m.depth() == 0);
            assert_eq!(m.panes[0].hot, Some(2));
        }
    }
    #[test]
    fn moving_inside_one_row_keeps_its_deadline_and_vertical_motion_is_immediate() {
        let mut m = Menu::new(&live(), fonts(), [1920, 1080], [100, 40], 1.);
        let now = Instant::now();
        let mut p = row(&m, 0, 1);
        m.motion(p, now);
        assert_eq!(m.panes[0].hot, Some(1));
        m.tick(now + OPEN_DELAY / 2, fonts());
        assert!(m.depth() == 0);
        p[0] += 5;
        m.motion(p, now + OPEN_DELAY / 2);
        m.tick(now + OPEN_DELAY, fonts());
        assert!(m.depth() > 0);
        p[1] = row(&m, 0, 2)[1];
        m.motion(p, now + OPEN_DELAY);
        assert_eq!(m.panes[0].hot, Some(2));
        assert!(m.depth() == 0);
    }
    #[test]
    fn diagonal_grace_is_bounded_and_cancelled_on_reversal() {
        let mut m = Menu::new(&live(), fonts(), [1920, 1080], [100, 40], 1.);
        let now = Instant::now();
        let start = row(&m, 0, 1);
        m.motion(start, now);
        m.click(start, fonts());
        let mut p = row(&m, 0, 2);
        p[0] += 60;
        m.motion(p, now);
        assert!(m.depth() > 0);
        let mut q = row(&m, 0, 3);
        q[0] += 110;
        m.motion(q, now + AIM_GRACE / 2);
        assert!(m.depth() > 0);
        m.tick(now + AIM_GRACE, fonts());
        assert!(m.depth() == 0);
        assert_eq!(m.panes[0].hot, Some(3));
        let later = now + Duration::from_secs(1);
        m.motion(start, later);
        m.click(start, fonts());
        m.motion(p, later);
        assert!(m.depth() > 0);
        p[0] -= 10;
        m.motion(p, later);
        assert!(m.depth() == 0);
        assert_eq!(m.panes[0].hot, Some(2));
    }
    #[test]
    fn parent_stays_in_place_when_submenu_opens_to_the_left() {
        for scale in [1.25, 1.75] {
            let mut m = Menu::new(&live(), fonts(), [1920, 1080], [1910, 1050], scale);
            m.motion(row(&m, 0, 1), Instant::now());
            let (origin, parent) = m.frame(fonts());
            m.open(fonts(), false);
            let (pos, both) = m.frame(fonts());
            assert!(pos[0] < origin[0]);
            assert!(pos[0] + both.width() as i32 <= 1920);
            assert!(pos[1] + both.height() as i32 <= 1080);
            let left = (origin[0] - pos[0]) as usize;
            let top = (origin[1] - pos[1]) as usize;
            // Exclude the few pixels covered by the submenu's shadow.
            let skip = ((SHADOW * 2. + 1.) * scale).ceil() as usize;
            for (y, line) in parent
                .pixels()
                .chunks_exact(parent.width() as usize)
                .enumerate()
            {
                let offset = (top + y) * both.width() as usize + left;
                let actual = &both.pixels()[offset..offset + line.len()];
                assert!(line[skip..] == actual[skip..], "scale {scale}, row {y}");
            }
        }
    }
    #[test]
    fn reopening_a_cached_submenu_clears_the_previous_hover() {
        let mut m = Menu::new(&live(), fonts(), [1920, 1080], [1910, 1060], 1.25);
        let normal = m.frame(fonts()).1;
        let p = row(&m, 0, 1);
        m.click(p, fonts());
        let first = m.frame(fonts());
        m.motion(row(&m, 1, 2), Instant::now());
        assert!(first.1.data() != m.frame(fonts()).1.data());
        m.motion(row(&m, 0, 4), Instant::now());
        m.motion([0, 0], Instant::now());
        assert!(normal.data() == m.frame(fonts()).1.data());
        m.click(p, fonts());
        assert!(m.panes[1].base.is_some());
        let again = m.frame(fonts());
        assert_eq!(first.0, again.0);
        assert!(first.1.data() == again.1.data());
    }
    #[test]
    fn overflow_and_missing_sensors() {
        let mut st = live();
        let data = st.devices[0].clone();
        st.devices = (0..60)
            .map(|i| {
                let mut d = data.clone();
                d.key = i.to_string();
                d
            })
            .collect();
        let mut menu = Menu::new(&st, fonts(), [800, 360], [5, 18], 1.);
        menu.key(Key::End, fonts());
        assert_eq!(menu.key(Key::Enter, fonts()), Some(7));
        menu.key(Key::Home, fonts());
        menu.key(Key::Right, fonts());
        let p = row(&menu, 1, 1);
        menu.wheel(p, 3);
        assert_eq!(menu.click(p, fonts()), Some(1008));
        menu.key(Key::End, fonts());
        assert_eq!(menu.key(Key::Enter, fonts()), Some(1118));
        menu.key(Key::Left, fonts());
        menu.key(Key::Up, fonts());
        assert_eq!(menu.key(Key::Enter, fonts()), Some(7));
        st.load(crate::model::placeholders());
        let mut m = Menu::new(&st, fonts(), [800, 600], [10, 10], 1.);
        m.click(row(&m, 0, 1), fonts());
        assert_eq!(m.click(row(&m, 1, 0), fonts()), None);
        assert_eq!(m.key(Key::Down, fonts()), None);
        assert_eq!(m.key(Key::Enter, fonts()), None);
    }
}
