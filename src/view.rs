use crate::{model::*, paint::*};
use tiny_skia::Pixmap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open(usize),
    ToggleVisibility(usize),
    Turn(i32),
    Source(i32),
    Step(bool, i32),
    Done,
    Reset,
    Page(i32),
    Retry,
}
#[derive(Clone, Debug)]
pub struct Hit {
    pub rect: [f32; 4],
    pub action: Action,
}
pub struct View {
    pub pixels: Pixmap,
    pub hits: Vec<Hit>,
}
impl View {
    pub fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits
            .iter()
            .find(|h| {
                let [u, v, w, t] = h.rect;
                x >= u && x < u + w && y >= v && y < v + t
            })
            .map(|h| h.action)
    }
}
#[derive(Default, PartialEq, Clone, Copy)]
pub enum Status {
    #[default]
    Scanning,
    Live,
    Lost,
    Demo,
}
#[derive(Default)]
pub struct State {
    pub cfg: Config,
    pub devices: Vec<Device>,
    pub selected: Option<String>,
    pub page: usize,
    pub status: Status,
    pub save_error: bool,
}
impl State {
    pub fn demo() -> Self {
        Self {
            devices: example(),
            status: Status::Demo,
            ..Self::default()
        }
    }
    pub fn load(&mut self, devices: Vec<Device>) {
        assert!(!devices.is_empty());
        self.devices = devices;
        self.status = Status::Live;
        self.update_selection();
    }
    // Keep indices in the full probe list, even when some rings are hidden.
    pub fn available(&self) -> impl Iterator<Item = (usize, &Device)> {
        self.devices
            .iter()
            .enumerate()
            .filter(|(_, d)| !d.sensors.is_empty())
    }
    pub fn visible(&self) -> impl Iterator<Item = (usize, &Device)> {
        self.available()
            .filter(|(_, d)| !self.cfg.hidden_devices.contains(&d.key))
    }
    fn update_selection(&mut self) {
        if self.index().is_none() {
            self.selected = None;
        }
        self.page = self.page.min(self.pages() - 1);
    }
    pub fn report(&self) -> String {
        let state = match self.status {
            Status::Demo => "ДЕМОНСТРАЦИЯ",
            Status::Live => "Текущие показания",
            Status::Scanning => "Поиск датчиков",
            Status::Lost => "Нет связи с датчиками",
        };
        let mut out=format!("\u{feff}Thermo 1.0.1   ·   {state}\r\n\r\nЗвёздочкой отмечен датчик, выбранный для кольца.\r\n");
        for d in &self.devices {
            let l = self.cfg.limits(d);
            let mode = if l.pin.is_none() {
                "Авто"
            } else {
                "Вручную"
            };
            let picked = d.picked(&l);
            out.push_str(&format!(
                "\r\n{}   ·   {}\r\n{}   |   жёлтый от {} °C   |   красный от {} °C\r\n",
                d.label, d.model, mode, l.warm, l.hot
            ));
            if picked.is_none() {
                out.push_str("Нет показаний для кольца.\r\n");
            }
            for s in &d.sensors {
                let mark = if picked == Some(s) { "*" } else { " " };
                out.push_str(&format!(" {mark}  {:.1} °C    {}\r\n", s.c, s.name));
            }
        }
        out
    }
    pub fn index(&self) -> Option<usize> {
        if self.cfg.read_only {
            return None;
        }
        let key = self.selected.as_ref()?;
        self.visible().find(|(_, d)| &d.key == key).map(|(i, _)| i)
    }
    pub fn pages(&self) -> usize {
        self.visible().count().div_ceil(self.cfg.columns * 2).max(1)
    }
    pub fn toggle_read_only(&mut self) {
        // Close the panel on its device's page, including during a rescan.
        self.act(Action::Done);
        self.cfg.read_only = !self.cfg.read_only;
    }
    // Returns true only for actions that change a setting.
    pub fn act(&mut self, a: Action) -> bool {
        // Cover keyboard, tray and any queued actions from a previous frame.
        if self.cfg.read_only
            && matches!(
                a,
                Action::Open(_)
                    | Action::Turn(_)
                    | Action::Step(..)
                    | Action::Source(_)
                    | Action::Reset
            )
        {
            return false;
        }
        match a {
            Action::Open(i) => {
                let key = self
                    .visible()
                    .find(|(n, _)| *n == i)
                    .map(|(_, d)| d.key.clone());
                if key.is_some() {
                    self.selected = key;
                }
            }
            Action::ToggleVisibility(i) => {
                let Some(d) = self.devices.get(i).filter(|d| !d.sensors.is_empty()) else {
                    return false;
                };
                if !self.cfg.hidden_devices.remove(&d.key) {
                    self.cfg.hidden_devices.insert(d.key.clone());
                }
                self.update_selection();
                return true;
            }
            Action::Done => {
                let position = self
                    .visible()
                    .position(|(_, d)| Some(&d.key) == self.selected.as_ref());
                if let Some(position) = position {
                    self.page = position / (self.cfg.columns * 2)
                }
                self.selected = None
            }
            Action::Turn(k) => {
                let list: Vec<_> = self.visible().map(|(_, d)| d).collect();
                if list.is_empty() {
                    return false;
                }
                let current = list
                    .iter()
                    .position(|d| Some(&d.key) == self.selected.as_ref())
                    .unwrap_or(0);
                let next = (current as i32 + k).rem_euclid(list.len() as i32);
                self.selected = Some(list[next as usize].key.clone());
            }
            Action::Page(k) => {
                self.page = (self.page as i32 + k).rem_euclid(self.pages() as i32) as usize
            }
            Action::Retry => {}
            _ => {
                let Some(i) = self.index() else { return false };
                let d = &self.devices[i];
                let mut l = self.cfg.limits(d);
                match a {
                    Action::Step(red, k) => l.adjust(red, k),
                    Action::Reset => l = d.kind.defaults(),
                    Action::Source(k) => d.cycle_sensor(&mut l, k),
                    _ => {}
                }
                if l == d.kind.defaults() {
                    self.cfg.devices.remove(&d.key);
                } else {
                    self.cfg.devices.insert(d.key.clone(), l);
                }
                return true;
            }
        }
        false
    }
    fn banner(&self) -> Option<&'static str> {
        if self.save_error {
            return Some("Не удалось сохранить настройки");
        }
        (self.status == Status::Demo).then_some("Демонстрационные данные")
    }
    fn columns(&self, n: usize) -> usize {
        let max = self.cfg.columns;
        if n > max && n <= 2 * max {
            n.div_ceil(2)
        } else {
            n.min(max).max(1)
        }
    }
    fn stride(&self) -> f32 {
        if self.cfg.names {
            135.
        } else {
            115.
        }
    }
    pub fn size(&self) -> (f32, f32) {
        if self.index().is_some() {
            return (392., 388.);
        }
        let count = self.visible().count();
        if count == 0 {
            return (342., 80.);
        }
        let cols = self.columns(count);
        let rows = if count > cols { 2. } else { 1. };
        let b = if self.banner().is_some() { 27. } else { 0. };
        let p = if self.pages() > 1 { 30. } else { 0. };
        (
            (cols as f32 * 96. + 26.).max(if b > 0. { 342. } else { 0. }),
            rows * self.stride() + 17. + b + p,
        )
    }
    pub fn widget_transparency(&self) -> u32 {
        if self.index().is_some() {
            0
        } else {
            self.cfg.background_transparency.min(MAX_TRANSPARENCY)
        }
    }
    pub fn draw(&self, fonts: &Fonts, scale: f32, hover: Option<Action>) -> View {
        let hover = hover.filter(|_| !self.cfg.read_only);
        let (w, h) = self.size();
        let mut b = Canvas::new(w, h, scale, fonts).with_theme(self.cfg.theme);
        if self.index().is_some() {
            b.surface(w, h, true);
        } else {
            b.background(w, h, false, self.widget_transparency());
        }
        let mut hits = vec![];
        if let Some(i) = self.index() {
            self.panel(&mut b, i, hover, &mut hits);
        } else if self.visible().next().is_none() {
            let (title, hint) = if self.available().next().is_some() {
                ("Все устройства скрыты", "ПКМ → «Устройства в виджете»")
            } else {
                match self.status {
                    Status::Scanning => ("Поиск датчиков…", "Ожидаем первые показания"),
                    Status::Lost => ("Нет связи с датчиками", "Нажмите, чтобы повторить поиск"),
                    _ => (
                        "Нет доступных датчиков",
                        "Проверьте права доступа и драйвер PawnIO",
                    ),
                }
            };
            if self.status == Status::Lost {
                hits.push(Hit {
                    rect: [0., 0., w, h],
                    action: Action::Retry,
                });
            }
            b.center(w / 2., 33., 16., title, WHITE, true, w - 24.);
            let (text, color) = if self.save_error {
                ("Не удалось сохранить настройки", RED)
            } else if self.status == Status::Lost {
                (hint, SKY)
            } else {
                (hint, MUTED)
            };
            b.center(w / 2., 56., 12.5, text, color, false, w - 24.);
        } else {
            let count = self.visible().count();
            let cols = self.columns(count);
            let start = self.page * 2 * cols;
            let shown = count.saturating_sub(start).min(2 * cols);
            for (j, (i, d)) in self.visible().skip(start).take(shown).enumerate() {
                let row = j / cols;
                let row_len = (shown - row * cols).min(cols);
                let x = w / 2. + 96. * ((j % cols) as f32 - (row_len as f32 - 1.) / 2.);
                let y = 53. + row as f32 * self.stride();
                let act = Action::Open(i);
                if !self.cfg.read_only {
                    hits.push(Hit {
                        rect: [x - 47., y - 46., 94., self.stride()],
                        action: act,
                    });
                }
                if hover == Some(act) {
                    b.rect(
                        x - 44.,
                        y - 43.,
                        88.,
                        self.stride() - 3.,
                        20.,
                        self.cfg.theme.ink(WHITE),
                        13,
                    )
                }
                let l = self.cfg.limits(d);
                let t = d.value(&l);
                b.gauge(x, y, l.zone(t), l.arc(t.unwrap_or_default()), d.kind);
                let num = if let Some(v) = t {
                    format!("{v}°C")
                } else {
                    "—".to_string()
                };
                b.center(
                    x,
                    y + 61.,
                    24.,
                    &num,
                    if t.is_some() { WHITE } else { GRAY },
                    true,
                    90.,
                );
                if self.cfg.names {
                    b.center(x, y + 82., 13., &d.label, MUTED, false, 92.)
                }
            }
            let mut bottom = h - 17.;
            if let Some(msg) = self.banner() {
                b.center(
                    w / 2.,
                    bottom,
                    12.5,
                    msg,
                    if self.save_error { RED } else { MUTED },
                    false,
                    w - 24.,
                );
                bottom -= 27.;
            }
            if self.pages() > 1 {
                for dir in [-1, 1] {
                    let x = w / 2. + dir as f32 * 47.;
                    let a = Action::Page(dir);
                    if self.cfg.theme == Theme::Light && hover == Some(a) {
                        b.dot(x, bottom - 5., 13., self.cfg.theme.ink(WHITE), 20);
                    }
                    b.arrow(
                        x,
                        bottom - 5.,
                        dir as f32,
                        if hover == Some(a) { WHITE } else { MUTED },
                    );
                    hits.push(Hit {
                        rect: [x - 20., bottom - 20., 40., 31.],
                        action: a,
                    })
                }
                b.center(
                    w / 2.,
                    bottom,
                    13.,
                    &format!("{} / {}", self.page + 1, self.pages()),
                    MUTED,
                    true,
                    54.,
                );
            }
        }
        View { pixels: b.pm, hits }
    }
    fn panel(&self, b: &mut Canvas, i: usize, hover: Option<Action>, hits: &mut Vec<Hit>) {
        let d = &self.devices[i];
        let l = self.cfg.limits(d);
        let val = d.value(&l);
        let zone = l.zone(val);
        let col = zone_color(zone);
        let ink = self.cfg.theme.ink(WHITE);
        let button = |b: &mut Canvas,
                      hits: &mut Vec<Hit>,
                      r: [f32; 4],
                      action: Action,
                      base: u32,
                      alpha: u8| {
            hits.push(Hit { rect: r, action });
            let [x, y, w, h] = r;
            b.rect(
                x,
                y,
                w,
                h,
                12.,
                base,
                if hover == Some(action) {
                    alpha.saturating_add(25)
                } else {
                    alpha
                },
            );
        };
        if self.visible().nth(1).is_some() {
            for dir in [-1, 1] {
                let x = 196. + dir as f32 * 157.;
                button(
                    b,
                    hits,
                    [x - 18., 17., 36., 34.],
                    Action::Turn(dir),
                    ink,
                    16,
                );
                b.arrow(x, 34., dir as f32, WHITE)
            }
        }
        b.center(196., 40., 18., &d.label, WHITE, true, 225.);
        b.center(196., 70., 13.5, &d.model, MUTED, false, 352.);
        b.gauge(58., 122., zone, l.arc(val.unwrap_or_default()), d.kind);
        let reading = val.map(|v| format!("{v}°C")).unwrap_or_else(|| "—".into());
        b.left(112., 120., 27., &reading, WHITE, true, 99.);
        let word = match zone {
            Zone::Cool => "Холодный",
            Zone::Normal => "Норма",
            Zone::Hot => "Горячий",
            Zone::Missing => "Нет данных",
        };
        b.left(219., 118., 15., word, col, true, 152.);
        let active = match d.picked(&l) {
            Some(s) => format!("{}  ·  {:.1} °C", s.name, s.c),
            None if l.pin.is_some() => "Выбранный датчик недоступен".into(),
            None if d.kind <= Kind::Board => "Проверьте доступ и драйвер".into(),
            None => "Накопитель не передаёт данные".into(),
        };
        b.left(112., 143., 13., &active, MUTED, false, 259.);
        b.rect(20., 169., 352., 41., 13., ink, 14);
        if !d.sensors.is_empty() || l.pin.is_some() {
            for dir in [-1, 1] {
                let x = 196. + dir as f32 * 154.;
                let a = Action::Source(dir);
                if self.cfg.theme == Theme::Light && hover == Some(a) {
                    b.dot(x, 189.5, 14., ink, 20);
                }
                hits.push(Hit {
                    rect: [x - 21., 169., 42., 41.],
                    action: a,
                });
                b.arrow(
                    x,
                    189.5,
                    dir as f32,
                    if hover == Some(a) { WHITE } else { SKY },
                );
            }
        }
        let source = if l.pin.is_some() {
            "Датчик выбран вручную"
        } else if d.sensors.is_empty() {
            "Авто  ·  ожидание данных"
        } else if d.picked(&l).is_some_and(Sensor::hotspot) {
            "Авто  ·  Hot Spot"
        } else {
            "Авто  ·  максимум датчиков"
        };
        b.center(196., 194.5, 14., source, WHITE, false, 265.);
        for (row, red) in [false, true].iter().copied().enumerate() {
            let y = 241. + row as f32 * 45.;
            let (c, name, v) = if red {
                (RED, "Горячий от", l.hot)
            } else {
                (YELLOW, "Норма от", l.warm)
            };
            b.dot(31., y, 5., c, 255);
            b.left(48., y + 5., 15., name, WHITE, false, 142.);
            for k in [-1, 1] {
                let x = 288. + k as f32 * 65.;
                let a = Action::Step(red, k);
                button(b, hits, [x - 19., y - 17., 38., 34.], a, ink, 19);
                b.line(&[(x - 5., y), (x + 5., y)], 2., ink, 255);
                if k > 0 {
                    b.line(&[(x, y - 5.), (x, y + 5.)], 2., ink, 255);
                }
            }
            b.center(288., y + 5.5, 16., &format!("{v}°C"), WHITE, true, 85.);
        }
        if self.save_error {
            b.left(
                24.,
                325.,
                13.,
                "Не удалось сохранить настройки",
                RED,
                true,
                340.,
            )
        } else {
            b.dot(31., 320., 5., GREEN, 255);
            b.left(
                48.,
                325.,
                13.5,
                &format!("Холодный ниже {}°C", l.warm),
                MUTED,
                false,
                320.,
            );
            if self.status == Status::Demo {
                b.left(287., 325., 13., "Демо", GRAY, false, 70.)
            }
        }
        button(b, hits, [20., 340., 168., 34.], Action::Reset, ink, 13);
        b.center(104., 362., 14., "Сбросить", MUTED, true, 147.);
        button(
            b,
            hits,
            [199., 340., 173., 34.],
            Action::Done,
            SKY,
            if hover == Some(Action::Done) {
                250
            } else {
                226
            },
        );
        b.center(285.5, 362., 14., "Готово", 0x0d2032, true, 148.);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_closes_the_panel_and_preserves_temperature_settings() {
        let mut app = State::demo();
        app.cfg.columns = 2;
        app.act(Action::Open(4));
        app.act(Action::Step(true, 3));
        app.act(Action::Source(1));
        let limits = app.cfg.devices.clone();
        app.toggle_read_only();
        assert!(app.cfg.read_only);
        assert_eq!(app.page, 1);
        assert!(app.selected.is_none());
        for action in [
            Action::Open(0),
            Action::Turn(1),
            Action::Step(false, 1),
            Action::Source(1),
            Action::Reset,
        ] {
            assert!(!app.act(action));
            assert!(app.selected.is_none());
        }
        app.act(Action::Page(-1));
        assert_eq!(app.page, 0);
        assert!(app.act(Action::ToggleVisibility(0)));
        app.load(example());
        assert_eq!(app.visible().count(), 4);
        assert_eq!(app.cfg.devices, limits);
        app.toggle_read_only();
        assert!(app.index().is_none());
        app.act(Action::Open(4));
        assert_eq!(app.index(), Some(4));
        assert!(app.act(Action::Step(true, 1)));
    }
    #[test]
    fn read_only_removes_hover_and_ring_clicks_but_keeps_navigation() {
        let fonts = Fonts::load();
        let mut app = State::default();
        app.load(example());
        app.cfg.columns = 2;
        app.cfg.names = false;
        for theme in [Theme::Dark, Theme::Light] {
            app.cfg.theme = theme;
            let before = app.draw(&fonts, 1., None);
            assert_eq!(before.hit(61., 53.), Some(Action::Open(0)));
            app.toggle_read_only();
            let frame = app.draw(&fonts, 1., Some(Action::Open(0)));
            assert_eq!(frame.pixels.data(), before.pixels.data());
            assert_eq!(frame.hit(61., 53.), None);
            assert_eq!(frame.hits.len(), 2);
            assert!(frame
                .hits
                .iter()
                .all(|h| matches!(h.action, Action::Page(_))));
            let arrow = app.draw(&fonts, 1., Some(Action::Page(1)));
            assert_eq!(frame.pixels.data(), arrow.pixels.data());
            app.toggle_read_only();
            let active = app.draw(&fonts, 1., Some(Action::Open(0)));
            assert_eq!(active.hit(61., 53.), Some(Action::Open(0)));
            assert!(active.pixels.data() != before.pixels.data());
        }
        app.toggle_read_only();
        app.load(placeholders());
        app.status = Status::Lost;
        assert_eq!(
            app.draw(&fonts, 1., None).hit(80., 30.),
            Some(Action::Retry)
        );
    }
    #[test]
    fn transparency_affects_only_the_widget_background() {
        let fonts = Fonts::load();
        let mut app = State::default();
        app.load(example());
        for theme in [Theme::Dark, Theme::Light] {
            app.cfg.theme = theme;
            app.cfg.background_transparency = 0;
            let original = app.draw(&fonts, 1., None).pixels;
            let sample = |img: &Pixmap, x, y| img.pixel(x, y).unwrap();
            assert_eq!(sample(&original, 61, 8).alpha(), 255);
            for value in (5..=50).step_by(5) {
                app.cfg.background_transparency = value;
                let result = app.draw(&fonts, 1., None).pixels;
                let alpha = ((255 * (100 - value) + 50) / 100) as u8;
                assert!(sample(&result, 61, 8).alpha().abs_diff(alpha) <= 1);
                assert_eq!(sample(&result, 0, 0).alpha(), 0);
                for (x, y) in [
                    (61, 53),
                    (30, 53),
                    (92, 53),
                    (188, 53),
                    (284, 53),
                    (318, 53),
                    (414, 53),
                ] {
                    let pixel = sample(&result, x, y);
                    assert_eq!(pixel.alpha(), 255, "{theme:?} ({x},{y})");
                    assert_eq!(sample(&original, x, y), pixel);
                }
                // Fully covered pixels of both the temperature and device labels.
                for (range, color) in [(92..118, WHITE), (121..145, MUTED)] {
                    let ink = theme.ink(color);
                    let mut count = 0;
                    for y in range {
                        for x in 20..102 {
                            let p = sample(&original, x, y);
                            if [p.red(), p.green(), p.blue()]
                                == [(ink >> 16) as u8, (ink >> 8) as u8, ink as u8]
                            {
                                assert_eq!(sample(&result, x, y), p);
                                count += 1;
                            }
                        }
                    }
                    assert!(count > 0, "missing text in {theme:?}");
                }
            }
            app.act(Action::Open(0));
            assert_eq!(app.widget_transparency(), 0);
            let settings = app.draw(&fonts, 1., None).pixels;
            app.cfg.background_transparency = 0;
            assert!(app.draw(&fonts, 1., None).pixels.data() == settings.data());
            app.act(Action::Done);
        }
    }
    #[test]
    fn light_theme_track_and_temperature_colors() {
        use tiny_skia::ColorU8;
        let fonts = Fonts::load();
        let mut app = State::default();
        app.load(example());
        let dark = app.draw(&fonts, 1., None).pixels;
        app.cfg.theme = Theme::Light;
        let light = app.draw(&fonts, 1., None).pixels;
        let paper = ColorU8::from_rgba(250, 249, 245, 255);
        let black = ColorU8::from_rgba(0, 0, 0, 255);
        let pixel = |p: &Pixmap, x, y| p.pixel(x, y).unwrap().demultiply();
        assert_eq!(pixel(&light, 61, 8), paper);
        assert_eq!(pixel(&light, 61, 53), black);
        // The right side of the CPU, GPU and board rings is yellow, red and green.
        for x in [92, 188, 284] {
            assert_eq!(pixel(&light, x, 53), pixel(&dark, x, 53));
        }
        let track = ColorU8::from_rgba(229, 231, 235, 255);
        for (x, y) in [(30, 53), (141, 26), (222, 53), (318, 53), (414, 53)] {
            assert_eq!(pixel(&light, x, y), track);
            assert_ne!(pixel(&dark, x, y), track);
        }
        app.act(Action::Open(1));
        let panel = app.draw(&fonts, 1., None).pixels;
        assert_eq!(pixel(&panel, 196, 8), paper);
        assert_eq!(pixel(&panel, 42, 95), track);
        assert_eq!(pixel(&panel, 353, 241), black);
        app.cfg.theme = Theme::Dark;
        app.act(Action::Done);
        assert_eq!(app.draw(&fonts, 1., None).pixels.data(), dark.data());
    }
    #[test]
    fn visibility_tracks_device_keys_and_keeps_settings() {
        let mut app = State::demo();
        app.cfg = serde_json::from_str(r#"{"locked":true}"#).unwrap();
        assert_eq!(app.visible().count(), 5);
        app.act(Action::Open(1));
        app.act(Action::Step(true, 3));
        app.act(Action::Source(1));
        assert!(app.act(Action::ToggleVisibility(1)));
        assert_eq!(app.index(), None);
        assert!(app.report().contains("GPU Hot Spot"));
        let saved = serde_json::to_string(&app.cfg).unwrap();
        let mut next = State::default();
        next.cfg = serde_json::from_str::<Config>(&saved).unwrap().validated();
        assert!(next.cfg.locked);
        next.load(placeholders());
        assert_eq!(next.available().count(), 0);
        assert!(!next.act(Action::ToggleVisibility(0)));
        let mut list = example();
        list.swap(0, 1);
        next.load(list);
        assert_eq!(next.available().count(), 5);
        assert_eq!(next.visible().next().unwrap().0, 1);
        assert!(next.act(Action::ToggleVisibility(0)));
        assert_eq!(next.visible().count(), 5);
        let l = next.cfg.limits(&next.devices[0]);
        assert_eq!(l.hot, 93);
        assert_eq!(l.pin.as_deref(), Some("1"));
    }
    #[test]
    fn hidden_rings_are_skipped_in_navigation_and_paging() {
        let mut app = State::demo();
        app.cfg.columns = 2;
        app.act(Action::Page(1));
        app.act(Action::ToggleVisibility(1));
        assert_eq!(app.pages(), 1);
        assert_eq!(app.page, 0);
        app.act(Action::Open(0));
        app.act(Action::Turn(1));
        assert_eq!(app.index(), Some(2));
        app.act(Action::Turn(-1));
        assert_eq!(app.index(), Some(0));
        app.act(Action::Turn(-1));
        assert_eq!(app.index(), Some(4));
        app.act(Action::Done);
        assert_eq!(app.page, 0);
        app.act(Action::Open(1));
        assert_eq!(app.index(), None);
    }
    #[test]
    fn all_hidden_and_reenabled_rings_have_correct_hits() {
        let fonts = Fonts::load();
        let mut app = State::default();
        app.load(example());
        let width = app.size().0;
        for i in 0..5 {
            assert!(app.act(Action::ToggleVisibility(i)));
        }
        assert_eq!(app.available().count(), 5);
        assert_eq!(app.visible().count(), 0);
        assert!(app.draw(&fonts, 1., None).hits.is_empty());
        app.act(Action::Turn(1));
        assert_eq!(app.index(), None);
        assert!(app.act(Action::ToggleVisibility(4)));
        assert!(app.size().0 < width);
        let frame = app.draw(&fonts, 1., None);
        assert_eq!(frame.hits.len(), 1);
        assert_eq!(frame.hit(61., 55.), Some(Action::Open(4)));
        app.act(Action::Open(4));
        assert_eq!(app.index(), Some(4));
        assert!(app
            .draw(&fonts, 1., None)
            .hits
            .iter()
            .all(|h| !matches!(h.action, Action::Turn(_))));
    }
    #[test]
    fn only_devices_with_readings_are_selectable() {
        let mut app = State::default();
        app.load(parse("D\tssd\ta\tSame\t\nT\t1\tTemperature\t35\nD\tssd\tb\tSame\t\nT\t1\tTemperature\t43\nD\tgpu\tg\tGPU\t\nT\t1\tTemperature\t0").unwrap());
        assert_eq!(app.available().count(), 2);
        assert!(!app.act(Action::ToggleVisibility(1)));
        assert!(app.act(Action::ToggleVisibility(3)));
        assert_eq!(app.visible().next().unwrap().1.key, "b");
        assert!(!app.act(Action::ToggleVisibility(80)));
    }
    #[test]
    fn report_marks_selected_sensor() {
        let app = State::demo();
        assert!(app.report().contains("*  92.0 °C    GPU Hot Spot"));
        assert!(!app.report().contains("*  73.0 °C    GPU Core"));
    }
    #[test]
    fn removal_never_moves_the_selected_limits() {
        let mut app = State::demo();
        app.act(Action::Open(4));
        app.act(Action::Step(true, 2));
        let mut list = app.devices.clone();
        list.remove(3);
        app.load(list);
        assert_eq!(app.index(), Some(3));
        assert_eq!(app.cfg.limits(&app.devices[3]).hot, 52);
        app.load(placeholders());
        assert_eq!(app.index(), None);
        assert_eq!(app.cfg.limits(&app.devices[3]).hot, 60);
    }
    #[test]
    fn paging() {
        let mut app = State::demo();
        app.cfg.columns = 2;
        assert_eq!(app.pages(), 2);
        app.act(Action::Page(1));
        app.act(Action::Open(4));
        assert_eq!(app.index(), Some(4));
        app.act(Action::Step(true, 1));
        app.act(Action::Done);
        assert_eq!(app.page, 1);
        assert_eq!(app.cfg.limits(&app.devices[4]).hot, 51);
        app.load(placeholders());
        assert_eq!(app.page, 0)
    }
    #[test]
    fn render_controls() {
        let fonts = Fonts::load();
        let mut app = State::demo();
        let frame = app.draw(&fonts, 1., None);
        assert_eq!(frame.hit(61., 55.), Some(Action::Open(0)));
        assert_eq!(frame.pixels.data()[3], 0);
        app.act(Action::Open(1));
        let p = app.draw(&fonts, 1.25, None);
        assert_eq!(p.hit(353., 241.), Some(Action::Step(false, 1)));
        assert_eq!(p.hit(254., 352.), Some(Action::Done));
        app.act(Action::Source(1));
        assert_eq!(
            app.devices[1].value(&app.cfg.limits(&app.devices[1])),
            Some(73)
        );
        app.act(Action::Reset);
        assert!(app.cfg.devices.is_empty());
    }
}
