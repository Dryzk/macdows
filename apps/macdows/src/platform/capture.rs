//! One capture worker per source. Drop stops capture and releases the native camera.

use super::*;

pub trait Feed {
    fn healthy(&self) -> bool;
}

struct Monitor {
    stopped: AtomicBool,
    alive: AtomicU64,
    start: Instant,
}

impl Monitor {
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}

pub struct Stream(Arc<Monitor>);
impl Drop for Stream {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::Release);
    }
}

impl Feed for Stream {
    fn healthy(&self) -> bool {
        !self.0.stopped.load(Ordering::Acquire)
            && self
                .0
                .now()
                .saturating_sub(self.0.alive.load(Ordering::Acquire))
                < 3500
    }
}

impl Stream {
    fn idle() -> Self {
        Self(Arc::new(Monitor {
            stopped: AtomicBool::new(false),
            alive: AtomicU64::new(0),
            start: Instant::now(),
        }))
    }

    pub(super) fn start(src: Source, id: u64, video: Video) -> Self {
        let work = Self::idle();
        let status = work.0.clone();
        thread::spawn(move || {
            capture(Camera::new(src), id, video, &status);
            status.stopped.store(true, Ordering::Release);
        });
        work
    }
}
// ScreenCaptureKit startup is relatively expensive. Once a genuine title
// drag is approaching the seam, prepare just that window on the capture
// thread. This thread has no video channel until the user crosses the edge.
#[cfg(target_os = "macos")]
pub(super) struct PreparedCapture {
    pub(super) src: Source,
    created: Instant,
    start: std::sync::mpsc::Sender<(u64, Video, Arc<Monitor>)>,
}

#[cfg(target_os = "macos")]
impl PreparedCapture {
    pub(super) fn new(src: Source) -> Self {
        let (start, rx) = std::sync::mpsc::channel();
        let prepared = Self {
            src,
            created: Instant::now(),
            start,
        };
        thread::spawn(move || {
            let camera = Camera::new(src);
            if let Ok((id, video, status)) = rx.recv_timeout(Duration::from_millis(900)) {
                if !status.stopped.load(Ordering::Acquire) {
                    capture(camera.or_else(|| Camera::new(src)), id, video, &status);
                }
                status.stopped.store(true, Ordering::Release);
            }
        });
        prepared
    }

    pub(super) fn use_for(self, src: Source, id: u64, video: &Video) -> Option<Stream> {
        if self.src != src || self.created.elapsed() >= Duration::from_millis(700) {
            return None;
        }
        let work = Stream::idle();
        self.start.send((id, video.clone(), work.0.clone())).ok()?;
        Some(work)
    }
}

fn capture(camera: Option<Camera>, id: u64, video: Video, status: &Monitor) {
    let Some(mut cam) = camera else {
        return;
    };
    let mut encoder = Encoder::default();
    let mut failed = 0;
    let mut first = true;
    let mut changed = Instant::now();
    while !status.stopped.load(Ordering::Acquire) {
        let cycle = Instant::now();
        status.alive.store(status.now(), Ordering::Release);
        if first && status.now() > 3000 {
            break;
        }
        if !video.ready() {
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        let delay = match cam.next_frame() {
            Err(()) => {
                failed += 1;
                if failed >= 5 {
                    break;
                }
                20
            }
            Ok(None) => 5,
            Ok(Some(frame)) => {
                failed = 0;
                encoder.set_pressure(video.pressure());
                match encoder.encode(&frame) {
                    Ok(Some(packet)) => {
                        if status.stopped.load(Ordering::Acquire) || !video.push(id, packet) {
                            break;
                        }
                        first = false;
                        changed = Instant::now();
                    }
                    Err(_) => break,
                    Ok(None) => {}
                }
                1000 / u64::from(video.fps())
            }
        };
        if !first
            && changed.elapsed() >= Duration::from_millis(195)
            && video.idle()
            && let Some(patch) = encoder.refine()
            && !video.push(id, patch)
        {
            break;
        }
        if let Some(time) = Duration::from_millis(delay).checked_sub(cycle.elapsed()) {
            thread::sleep(time);
        }
    }
}
