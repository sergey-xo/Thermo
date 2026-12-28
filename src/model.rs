use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Kind {
    Cpu,
    Gpu,
    Board,
    Nvme,
    Ssd,
    Hdd,
    Disk,
}
impl Kind {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "cpu" => Self::Cpu,
            "gpu" => Self::Gpu,
            "board" => Self::Board,
            "nvme" => Self::Nvme,
            "ssd" => Self::Ssd,
            "hdd" => Self::Hdd,
            "disk" => Self::Disk,
            _ => return None,
        })
    }
    pub fn defaults(self) -> Limits {
        let (warm, hot) = match self {
            Self::Cpu => (60, 85),
            Self::Gpu => (65, 90),
            Self::Board => (45, 65),
            Self::Hdd => (40, 50),
            Self::Nvme => (50, 70),
            Self::Ssd | Self::Disk => (45, 60),
        };
        Limits {
            warm,
            hot,
            pin: None,
        }
    }
    fn caption(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Board => "Плата",
            Self::Nvme => "NVMe",
            Self::Ssd => "SSD",
            Self::Hdd => "HDD",
            Self::Disk => "Диск",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Limits {
    pub warm: i32,
    pub hot: i32,
    #[serde(default)]
    pub pin: Option<String>,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Zone {
    Cool,
    Normal,
    Hot,
    Missing,
}
impl Limits {
    pub fn adjust(&mut self, red: bool, delta: i32) {
        if red {
            self.hot = (self.hot + delta).clamp(self.warm + 1, 150)
        } else {
            self.warm = (self.warm + delta).clamp(1, self.hot - 1)
        }
    }
    pub fn zone(&self, value: Option<i32>) -> Zone {
        match value {
            None => Zone::Missing,
            Some(t) if t >= self.hot => Zone::Hot,
            Some(t) if t >= self.warm => Zone::Normal,
            _ => Zone::Cool,
        }
    }
    // Place thresholds at 55% and 80% of a revolution for every device.
    pub fn arc(&self, t: i32) -> f32 {
        let (v, w, h) = (t as f32, self.warm as f32, self.hot as f32);
        if v < w {
            0.55 * (v / w).max(0.)
        } else if v < h {
            0.55 + 0.25 * (v - w) / (h - w)
        } else {
            (0.8 + 0.2 * (v - h) / (h - w).max(10.)).min(1.)
        }
    }
}
#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    #[default]
    #[serde(other)]
    Dark,
}
pub const MAX_TRANSPARENCY: u32 = 50;
pub const TRANSPARENCY_STEP: u32 = 5;

#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Blur {
    Off,
    Medium,
    Strong,
    #[default]
    #[serde(other)]
    Soft,
}
impl Blur {
    pub const LEVELS: [Self; 4] = [Self::Off, Self::Soft, Self::Medium, Self::Strong];
    /// Standard deviation in composition units. The widget keeps its own
    /// alpha. Disabling the filter should expose the unfiltered desktop.
    pub fn sigma(self, transparency: u32) -> f32 {
        if transparency == 0 {
            return 0.;
        }
        match self {
            Self::Off => 0.,
            Self::Soft => 1.6,
            Self::Medium => 4.,
            Self::Strong => 10.,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub pos: Option<[i32; 2]>,
    pub scale: u32,
    pub top: bool,
    pub locked: bool,
    pub read_only: bool,
    pub theme: Theme,
    pub background_transparency: u32,
    pub blur: Blur,
    pub seconds: u32,
    pub names: bool,
    pub columns: usize,
    pub devices: BTreeMap<String, Limits>,
    pub hidden_devices: BTreeSet<String>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            pos: None,
            scale: 100,
            top: false,
            locked: false,
            read_only: false,
            theme: Theme::default(),
            background_transparency: 0,
            blur: Blur::default(),
            seconds: 2,
            names: true,
            columns: 6,
            devices: BTreeMap::new(),
            hidden_devices: BTreeSet::new(),
        }
    }
}
impl Config {
    pub fn can_center(&self) -> bool {
        // In viewing mode the explicit Center command stays available even if dragging is locked.
        self.read_only || !self.locked
    }
    pub fn validated(mut self) -> Self {
        self.scale = self.scale.clamp(65, 200);
        self.background_transparency = (self.background_transparency.min(MAX_TRANSPARENCY)
            + TRANSPARENCY_STEP / 2)
            / TRANSPARENCY_STEP
            * TRANSPARENCY_STEP;
        self.columns = self.columns.clamp(2, 8);
        if ![1, 2, 5, 10].contains(&self.seconds) {
            self.seconds = 2
        }
        self.devices
            .retain(|_, l| l.warm > 0 && l.warm < l.hot && l.hot <= 150);
        self.pos = self
            .pos
            .filter(|p| p.iter().all(|i| (-100000..=100000).contains(i)));
        self
    }
    pub fn limits(&self, d: &Device) -> Limits {
        self.devices
            .get(&d.key)
            .cloned()
            .unwrap_or_else(|| d.kind.defaults())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub key: String,
    pub model: String,
    pub kind: Kind,
    pub label: String,
    pub sensors: Vec<Sensor>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Sensor {
    pub key: String,
    pub name: String,
    pub c: f32,
}
impl Sensor {
    pub fn hotspot(&self) -> bool {
        let name = self.name.to_ascii_lowercase().replace([' ', '-', '_'], "");
        name.contains("hotspot") || name == "gpujunction" || name == "gpujunctiontemperature"
    }
    fn valid(&self, kind: Kind) -> bool {
        if !self.c.is_finite() || self.c <= 0. || self.c > 150. {
            return false;
        }
        let n = self.name.to_ascii_lowercase();
        if [
            "warning",
            "critical",
            "distance",
            "tjmax",
            "tj max",
            "threshold",
            "limit",
            "offset",
            "margin",
            "trip point",
            "historical",
            "maximum temperature",
            "minimum temperature",
        ]
        .iter()
        .any(|term| n.contains(term))
        {
            return false;
        }
        if kind == Kind::Board {
            // Super I/O can mirror CPU/package data or expose disconnected inputs.
            if n == "cpu"
                || n.starts_with("cpu core")
                || n.contains("cpu package")
                || n.starts_with("cpu socket")
                || n.starts_with("cpu diode")
                || n.starts_with("gpu core")
                || [127., 128.].contains(&self.c)
            {
                return false;
            }
        }
        true
    }
}
impl Device {
    pub fn picked(&self, l: &Limits) -> Option<&Sensor> {
        if let Some(key) = &l.pin {
            return self.sensors.iter().find(|s| &s.key == key);
        }
        self.sensors
            .iter()
            .max_by(|a, b| a.hotspot().cmp(&b.hotspot()).then(a.c.total_cmp(&b.c)))
    }
    pub fn value(&self, l: &Limits) -> Option<i32> {
        self.picked(l).map(|s| s.c.round() as i32)
    }
    pub fn cycle_sensor(&self, l: &mut Limits, by: i32) {
        if l.pin.is_some() && self.picked(l).is_none() {
            l.pin = None;
            return;
        }
        let n = self.sensors.len() as i32 + 1;
        let here = self
            .sensors
            .iter()
            .position(|s| Some(&s.key) == l.pin.as_ref())
            .map(|i| 1 + i as i32)
            .unwrap_or(0);
        let next = (here + by).rem_euclid(n);
        l.pin = if next == 0 {
            None
        } else {
            Some(self.sensors[next as usize - 1].key.clone())
        };
    }
    fn absent(kind: Kind) -> Self {
        let caption = kind.caption().to_owned();
        Self {
            key: format!("unknown/{:?}", kind),
            kind,
            label: caption.clone(),
            model: caption + " · нет данных",
            sensors: vec![],
        }
    }
}
pub fn placeholders() -> Vec<Device> {
    [Kind::Cpu, Kind::Gpu, Kind::Board, Kind::Disk]
        .into_iter()
        .map(Device::absent)
        .collect()
}
pub fn parse(input: &str) -> Option<Vec<Device>> {
    let mut list = Vec::<Device>::new();
    for line in input.lines() {
        let f = line.split('\t').collect::<Vec<_>>();
        match f.as_slice() {
            ["D", kind, key, model, label] if !key.is_empty() => {
                let kind = Kind::parse(kind)?;
                list.push(Device {
                    kind,
                    key: key.to_string(),
                    model: model.to_string(),
                    label: label.to_string(),
                    sensors: vec![],
                });
            }
            ["T", key, name, v] if !key.is_empty() => {
                let d = list.last_mut()?;
                if let Ok(c) = v.parse() {
                    let s = Sensor {
                        key: key.to_string(),
                        name: name.to_string(),
                        c,
                    };
                    if s.valid(d.kind) && !d.sensors.iter().any(|old| old.key == s.key) {
                        d.sensors.push(s)
                    }
                }
            }
            _ => return None,
        }
    }
    for k in [Kind::Cpu, Kind::Gpu, Kind::Board] {
        if !list.iter().any(|d| d.kind == k) {
            list.push(Device::absent(k))
        }
    }
    if !list.iter().any(|d| d.kind > Kind::Board) {
        list.push(Device::absent(Kind::Disk))
    }
    list.sort_by_key(|d| d.kind.min(Kind::Nvme));
    for i in 0..list.len() {
        let k = list[i].kind;
        let ordinal = 1 + list[..i].iter().filter(|d| d.kind == k).count();
        let same = list.iter().filter(|d| d.kind == k).count();
        let d = &mut list[i];
        if d.label.is_empty() {
            d.label = if same > 1 {
                format!("{} {}", k.caption(), ordinal)
            } else {
                k.caption().into()
            };
        }
        if d.model.is_empty() {
            d.model = d.label.clone()
        }
        d.sensors.sort_by(|a, b| a.key.cmp(&b.key));
    }
    Some(list)
}
pub fn example() -> Vec<Device> {
    parse(concat!(
    "D\tcpu\tc\tAMD Ryzen 7 7800X3D\tCPU\nT\t1\tCPU (Tctl/Tdie)\t64\nT\t2\tCore #1\t57\n",
    "D\tgpu\tg\tNVIDIA GeForce RTX 4070 Ti\tGPU\nT\t1\tGPU Core\t73\nT\t2\tGPU Hot Spot\t92\nT\t3\tGPU Memory Junction\t84\n",
    "D\tboard\tm\tMSI MAG B650 TOMAHAWK WIFI\tПлата\nT\t1\tSystem\t31\nT\t2\tChipset\t38\n",
    "D\tnvme\tn\tSamsung SSD 990 PRO 2 TB  ·  Диск 0 C:\tNVMe C:\nT\t1\tComposite Temperature\t42\nT\t2\tTemperature #1\t47\n",
    "D\thdd\th\tWD Blue 4 TB  ·  Диск 1 D:\tHDD D:\nT\t1\tTemperature\t35\n")).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds() {
        let mut l = Kind::Cpu.defaults();
        assert_eq!(l.zone(None), Zone::Missing);
        assert_eq!(l.zone(Some(59)), Zone::Cool);
        assert_eq!(l.zone(Some(60)), Zone::Normal);
        assert_eq!(l.zone(Some(85)), Zone::Hot);
        l.adjust(false, 100);
        assert_eq!(l.warm, 84);
        l.adjust(true, -100);
        assert_eq!(l.hot, 85);
        for t in 0..151 {
            assert!((0.0..=1.0).contains(&l.arc(t)));
            assert!(l.arc(t) <= l.arc(t + 1));
        }
    }
    #[test]
    fn cpu_thermal_margin_is_not_heat() {
        let d=parse("D\tcpu\tc\tCPU\t\nT\t1\tCore #1 Distance to TjMax\t91\nT\t2\tCore #1\t41.7\nT\t3\tCPU Package\t40").unwrap();
        assert_eq!(d[0].value(&Kind::Cpu.defaults()), Some(42));
    }
    #[test]
    fn hot_spot_before_vram() {
        let mut d = example().remove(1);
        d.sensors[2].c = 101.;
        let mut l = d.kind.defaults();
        assert_eq!(d.value(&l), Some(92));
        l.pin = Some("1".into());
        assert_eq!(d.value(&l), Some(73));
        d.sensors.remove(0);
        assert_eq!(d.value(&l), None);
        l.pin = None;
        d.sensors.remove(0);
        assert_eq!(d.value(&l), Some(101));
    }
    #[test]
    fn no_threshold_or_bad_sensor() {
        let d=parse("D\tnvme\t1\tDrive\t\nT\t1\tCritical Temperature\t92\nT\t2\tWarning Temperature\t81\nT\t3\tTemperature\tNaN\nT\t4\tT\t0\nT\t5\tT\t255\nT\t6\tComposite Temperature\t38\nT\t7\tTemperature #2\t46").unwrap();
        assert_eq!(d[3].value(&Kind::Nvme.defaults()), Some(46));
        assert_eq!(d[3].sensors.len(), 2);
    }
    #[test]
    fn individual_settings() {
        let d = parse("D\tssd\tA\tSame\t\nD\tssd\tB\tSame\t").unwrap();
        let mut c = Config::default();
        c.devices.insert("B".into(), Kind::Hdd.defaults());
        let json = serde_json::to_string(&c).unwrap();
        let back = serde_json::from_str::<Config>(&json).unwrap().validated();
        assert_eq!(back.limits(&d[3]).hot, 60);
        assert_eq!(back.limits(&d[4]).hot, 50);
        assert_eq!(d[4].label, "SSD 2");
    }
    #[test]
    fn read_only_is_optional_and_independent_of_drag_lock() {
        let old = r#"{"locked":true,"theme":"light","hidden_devices":["disk/1"]}"#;
        let mut cfg: Config = serde_json::from_str(old).unwrap();
        assert!(!cfg.read_only && !cfg.can_center());
        for (read_only, locked) in [(true, true), (true, false), (false, false)] {
            cfg.read_only = read_only;
            cfg.locked = locked;
            let json = serde_json::to_string(&cfg).unwrap();
            cfg = serde_json::from_str::<Config>(&json).unwrap().validated();
            assert_eq!(cfg.read_only, read_only);
            assert_eq!(cfg.locked, locked);
            assert!(cfg.can_center());
            assert_eq!(cfg.theme, Theme::Light);
            assert!(cfg.hidden_devices.contains("disk/1"));
        }
    }
    #[test]
    fn blur_preserves_the_original_visibility_setting() {
        let mut cfg: Config =
            serde_json::from_str(r#"{"background_transparency":50,"theme":"light"}"#).unwrap();
        assert_eq!(cfg.blur, Blur::Soft);
        assert_eq!(cfg.blur.sigma(50), 1.6);
        let mut prev = -1.;
        for blur in Blur::LEVELS {
            cfg.blur = blur;
            cfg = serde_json::from_str::<Config>(&serde_json::to_string(&cfg).unwrap())
                .unwrap()
                .validated();
            assert_eq!(cfg.blur, blur);
            assert_eq!(cfg.background_transparency, 50);
            assert_eq!(cfg.theme, Theme::Light);
            assert_eq!(blur.sigma(0), 0.);
            assert!(blur.sigma(50) > prev);
            assert_eq!(blur.sigma(5), blur.sigma(50));
            prev = blur.sigma(50);
        }
        assert_eq!(Blur::Off.sigma(50), 0.);
    }
    #[test]
    fn background_transparency_defaults_to_opaque_and_round_trips() {
        let mut cfg: Config = serde_json::from_str(r#"{"theme":"light","locked":true}"#).unwrap();
        assert_eq!(cfg.background_transparency, 0);
        for value in (0..=50).step_by(5) {
            cfg.background_transparency = value;
            cfg = serde_json::from_str::<Config>(&serde_json::to_string(&cfg).unwrap())
                .unwrap()
                .validated();
            assert_eq!(cfg.background_transparency, value);
            assert!(cfg.locked);
            assert_eq!(cfg.theme, Theme::Light);
        }
        cfg.background_transparency = u32::MAX;
        assert_eq!(cfg.validated().background_transparency, 50);
    }
    #[test]
    fn theme_defaults_to_dark_and_keeps_other_settings() {
        let old = r#"{"locked":true,"hidden_devices":["disk/1"]}"#;
        let mut cfg: Config = serde_json::from_str(old).unwrap();
        assert_eq!(cfg.theme, Theme::Dark);
        for theme in [Theme::Light, Theme::Dark] {
            cfg.theme = theme;
            let json = serde_json::to_string(&cfg).unwrap();
            cfg = serde_json::from_str::<Config>(&json).unwrap().validated();
            assert_eq!(cfg.theme, theme);
            assert!(cfg.locked && cfg.hidden_devices.contains("disk/1"));
        }
    }
    #[test]
    fn position_lock_is_optional_and_persists() {
        let mut cfg: Config = serde_json::from_str(r#"{"top":true,"pos":[-320,42]}"#).unwrap();
        assert!(!cfg.locked);
        for locked in [true, false] {
            cfg.locked = locked;
            let json = serde_json::to_string(&cfg).unwrap();
            cfg = serde_json::from_str::<Config>(&json).unwrap().validated();
            assert_eq!(cfg.locked, locked);
            assert!(cfg.top);
            assert_eq!(cfg.pos, Some([-320, 42]));
        }
    }
    #[test]
    fn invalid_settings_safe() {
        let c = serde_json::from_str::<Config>(
            r#"{"columns":0,"seconds":0,"devices":{"A":{"warm":85,"hot":20}}}"#,
        )
        .unwrap()
        .validated();
        assert_eq!(c.columns, 2);
        assert_eq!(c.seconds, 2);
        assert!(c.devices.is_empty());
    }
    #[test]
    fn board_does_not_duplicate_cpu_or_disconnected_input() {
        let d=parse("D\tboard\tm\tMB\t\nT\t1\tCPU\t87\nT\t2\tSystem\t36\nT\t3\tVRM MOS\t61\nT\t4\tAuxiliary\t127\n").unwrap();
        assert_eq!(d[2].value(&Kind::Board.defaults()), Some(61))
    }
    #[test]
    fn no_standin_temp() {
        assert_eq!(parse("").unwrap(), placeholders());
        assert_eq!(parse("T\t1\tFake\t40"), None);
        assert!(placeholders()
            .iter()
            .all(|d| d.value(&d.kind.defaults()).is_none()));
    }
}
