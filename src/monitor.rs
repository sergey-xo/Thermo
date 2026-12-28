use crate::model::{self, Device};
use std::io::{self, BufRead, BufReader};

// Accept only complete frames. A partial write or crash cannot be mistaken for
// a set of valid measurements. Ignore unrelated library stdout outside a frame.
pub fn read_frames<R: io::Read>(reader: R, mut accept: impl FnMut(Vec<Device>) -> bool) {
    let mut collecting = false;
    let mut data = String::new();
    for line in BufReader::new(reader).lines().map_while(Result::ok) {
        match line.trim_start_matches('\u{feff}') {
            "BEGIN" => {
                data.clear();
                collecting = true;
            }
            "END" if collecting => {
                collecting = false;
                if let Some(devices) = model::parse(&data) {
                    if !accept(devices) {
                        return;
                    }
                }
            }
            s if collecting && (s.starts_with("D\t") || s.starts_with("T\t")) => {
                if data.len() + s.len() > 2_000_000 {
                    collecting = false;
                    data.clear();
                    continue;
                }
                data.push_str(s);
                data.push('\n')
            }
            _ => {}
        }
    }
}

#[cfg(windows)]
pub mod process {
    use super::*;
    use std::{
        env, fs,
        os::windows::process::CommandExt,
        path::Path,
        process::{Child, Command, Stdio},
        sync::{Arc, Mutex},
        thread,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    type Snapshot = Arc<Mutex<Option<(Instant, Vec<Device>)>>>;
    pub struct Probe {
        child: Child,
        incoming: Snapshot,
        last: Instant,
    }
    impl Probe {
        pub fn start(seconds: u32, dir: &Path) -> io::Result<Self> {
            let sensor_dir = env::current_exe()?
                .parent()
                .ok_or_else(|| io::Error::other("Path"))?
                .join("sensors");
            let log = dir.join("sensors.log");
            let _ = fs::create_dir_all(dir);
            if log.metadata().is_ok_and(|m| m.len() > 512 * 1024) {
                let _ = fs::rename(&log, dir.join("sensors.old.log"));
            }
            let errors = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null());
            let mut child = Command::new(sensor_dir.join("Probe.exe"))
                .current_dir(sensor_dir)
                .arg((seconds * 1000).to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(errors)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()?;
            let stdout = child.stdout.take().unwrap();
            // Keep only the most recent complete frame while a system menu is open.
            let incoming: Snapshot = Arc::new(Mutex::new(None));
            let out = Arc::clone(&incoming);
            thread::spawn(move || {
                read_frames(stdout, |d| {
                    if let Ok(mut slot) = out.lock() {
                        *slot = Some((Instant::now(), d));
                        true
                    } else {
                        false
                    }
                })
            });
            Ok(Self {
                child,
                incoming,
                last: Instant::now(),
            })
        }
        pub fn check(&mut self) -> Result<Option<Vec<Device>>, ()> {
            let next = self.incoming.lock().map_err(|_| ())?.take();
            if let Some((at, _)) = &next {
                self.last = *at;
            }
            if self.child.try_wait().map_err(|_| ())?.is_some()
                || self.last.elapsed() > Duration::from_secs(30)
            {
                Err(())
            } else {
                Ok(next.map(|(_, devices)| devices))
            }
        }
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            drop(self.child.stdin.take());
            for _ in 0..30 {
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn probe_wire_format() {
        use crate::model::Kind;
        let mut frames = vec![];
        super::read_frames(&include_bytes!("../bridge/fixture.txt")[..], |frame| {
            frames.push(frame);
            true
        });
        assert_eq!(frames.len(), 1);
        let f = &frames[0];
        assert_eq!(f[1].model, "Проверка GPU");
        assert_eq!(f[1].value(&Kind::Gpu.defaults()), Some(80));
        assert_eq!(f[3].value(&Kind::Nvme.defaults()), Some(48));
    }
    #[test]
    fn frame_boundaries() {
        let mut frames = vec![];
        super::read_frames("log\r\n\u{feff}BEGIN\r\nD\tcpu\t1\tМодель\tCPU\r\nT\tid\tCore\t48.4\r\nEND\r\nBEGIN\nD\tcpu\t2\tother\tCPU\n".as_bytes(),|frame|{frames.push(frame);true});
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0][0].model, "Модель");
        assert_eq!(frames[0][0].sensors[0].c, 48.4);
    }
}
