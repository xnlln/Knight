//! WGC monitor capture with GPU cropping and one replaceable CPU frame.
pub use analyzer_storage::Region;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
mod selection;
mod wgc;
pub use selection::select_region;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Invalid capture region: {0}")]
    Region(String),
    #[error("Windows capture: {0}")]
    Windows(#[from] windows::core::Error),
    #[error("Capture worker: {0}")]
    Worker(String),
}

#[derive(Debug, Clone)]
pub struct Monitor {
    pub name: String,
    pub region: Region,
    pub(crate) handle: isize,
}

pub fn monitors() -> Result<Vec<Monitor>, Error> {
    wgc::monitors()
}

pub fn validate_region(region: &Region, displays: &[Monitor]) -> Result<usize, Error> {
    if region.width < 16 || region.height < 16 || region.width > 8192 || region.height > 8192 {
        return Err(Error::Region(
            "size must be between 16 and 8192 pixels".into(),
        ));
    }
    displays.iter().position(|m| {
        i64::from(region.x) >= i64::from(m.region.x) && i64::from(region.y) >= i64::from(m.region.y)
            && i64::from(region.x) + i64::from(region.width) <= i64::from(m.region.x) + i64::from(m.region.width)
            && i64::from(region.y) + i64::from(region.height) <= i64::from(m.region.y) + i64::from(m.region.height)
    }).ok_or_else(|| Error::Region("rectangle must fit within one connected monitor; select again after changing displays".into()))
}

pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub captured: Instant,
    pub copy_ms: f32,
}

pub struct Capture {
    latest: Arc<Mutex<Option<Frame>>>,
    status: Arc<Mutex<String>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
}
impl Capture {
    pub fn start(region: Region, fps: u32) -> Result<Self, Error> {
        Self::start_with_update_callback(region, fps, || {})
    }

    pub fn start_with_update_callback(
        region: Region,
        fps: u32,
        on_update: impl Fn() + Send + 'static,
    ) -> Result<Self, Error> {
        let displays = monitors()?;
        let monitor = displays[validate_region(&region, &displays)?].clone();
        let this = Self {
            latest: Default::default(),
            status: Arc::new(Mutex::new("Starting WGC".into())),
            stop: Default::default(),
            paused: Default::default(),
            finished: Default::default(),
        };
        let (latest, status, stop, paused, finished) = (
            this.latest.clone(),
            this.status.clone(),
            this.stop.clone(),
            this.paused.clone(),
            this.finished.clone(),
        );
        std::thread::Builder::new().name("wgc-capture".into()).spawn(move || {
            let set_status = |s: String| { if let Ok(mut v)=status.lock(){*v=s;} };
            let run = || -> Result<(), Error> {
                let _apartment = wgc::Apartment::new()?;
                let mut backend: Option<wgc::Backend> = None;
                let interval=Duration::from_secs_f64(1.0/f64::from(fps.clamp(1,30)));
                let mut last_frame=Instant::now();let mut received_first=false;
                while !stop.load(Ordering::Relaxed) {
                    let started=Instant::now();
                    if paused.load(Ordering::Relaxed) {
                        backend.take(); set_status("Paused".into());
                    } else {
                        if backend.is_none() { backend=Some(wgc::Backend::new(&monitor,&region)?); last_frame=Instant::now();received_first=false; }
                        if let Some(b)=&mut backend {
                            if let Some(frame)=b.frame()? {
                                last_frame=Instant::now();received_first=true;
                                if let Ok(mut slot)=latest.lock(){ *slot=Some(frame); }
                                set_status("Live · Windows Graphics Capture".into());
                                on_update();
                            } else if !received_first && last_frame.elapsed()>Duration::from_secs(10) {
                                return Err(Error::Worker("No frames for 10 seconds. Check display availability, protected content, and Windows capture permissions.".into()));
                            }
                        }
                    }
                    // Short sleeps keep stop responsive, including at 1 FPS.
                    while started.elapsed()<interval && !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }
                Ok(())
            };
            if let Err(e)=run(){set_status(e.to_string());} else {set_status("Stopped".into());}
            finished.store(true,Ordering::Release);
            on_update();
        }).map_err(|e|Error::Worker(e.to_string()))?;
        Ok(this)
    }
    pub fn take_frame(&self) -> Option<Frame> {
        self.latest.lock().ok()?.take()
    }
    pub fn status(&self) -> String {
        self.status
            .lock()
            .map_or_else(|_| "Capture state unavailable".into(), |v| v.clone())
    }
    pub fn pause(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }
    pub fn finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn display() -> Monitor {
        Monitor {
            name: "test".into(),
            region: Region {
                x: -1920,
                y: 0,
                width: 1920,
                height: 1080,
            },
            handle: 0,
        }
    }
    #[test]
    fn negative_origin_and_edges() {
        assert!(
            validate_region(
                &Region {
                    x: -1920,
                    y: 0,
                    width: 1920,
                    height: 1080
                },
                &[display()]
            )
            .is_ok()
        );
    }
    #[test]
    fn reject_cross_monitor_empty_and_overflow() {
        for r in [
            Region {
                x: -10,
                y: 0,
                width: 100,
                height: 100,
            },
            Region {
                x: -100,
                y: 0,
                width: 0,
                height: 100,
            },
            Region {
                x: i32::MAX,
                y: 0,
                width: u32::MAX,
                height: 100,
            },
        ] {
            assert!(validate_region(&r, &[display()]).is_err());
        }
    }
    #[test]
    #[ignore = "requires an interactive Windows desktop and D3D11 GPU"]
    fn real_wgc_frame() {
        eprintln!("WGC: enumerating monitors");
        let m = monitors().unwrap().remove(0);
        eprintln!("WGC: monitor {m:?}");
        let c = Capture::start(
            Region {
                x: m.region.x + 20,
                y: m.region.y + 20,
                width: 128,
                height: 128,
            },
            5,
        )
        .unwrap();
        let get_frame = || {
            let until = Instant::now() + Duration::from_secs(8);
            loop {
                if let Some(f) = c.take_frame() {
                    return f;
                }
                assert!(Instant::now() < until, "{}", c.status());
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let f = get_frame();
        assert_eq!(f.rgba.len(), 128 * 128 * 4);
        assert!(f.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        c.pause(true);
        let until = Instant::now() + Duration::from_secs(3);
        while c.status() != "Paused" {
            assert!(Instant::now() < until, "{}", c.status());
            std::thread::sleep(Duration::from_millis(20));
        }
        c.take_frame();
        std::thread::sleep(Duration::from_millis(300));
        assert!(c.take_frame().is_none());
        c.pause(false);
        let f = get_frame();
        assert_eq!(f.rgba.len(), 128 * 128 * 4);
        c.stop.store(true, Ordering::Relaxed);
        let until = Instant::now() + Duration::from_secs(3);
        while !c.finished() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(c.status(), "Stopped");
    }
}
