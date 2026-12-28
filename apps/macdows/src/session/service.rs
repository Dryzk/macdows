//! The worker thread and the status snapshot shared with the dashboard.

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Local,
    Driving,
    Receiving,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u64,
    pub title: String,
    pub outgoing: bool,
    pub minimized: bool,
    pub zoomed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub sharing: bool,
    pub activity: Activity,
    pub layout: Layout,
    pub ready: bool,
    pub display: Option<Rect>,
    pub preparing: bool,
    pub native_pointer: bool,
    pub peer_video: bool,
    pub windows: Vec<WindowInfo>,
    pub notice: Option<(Instant, &'static str)>,
}

impl Status {
    pub(crate) fn new(layout: Layout) -> Self {
        Self {
            layout,
            sharing: false,
            ready: false,
            display: None,
            preparing: false,
            native_pointer: false,
            activity: Activity::Local,
            peer_video: false,
            windows: Vec::new(),
            notice: None,
        }
    }
}

#[derive(Copy, Clone)]
pub enum Command {
    Layout(Layout),
    Window(u64, WindowAction),
    Local,
    ReturnAll,
    Stop,
}

#[derive(Debug, Clone, Copy)]
pub enum WindowAction {
    Recall,
    Reveal,
    Zoom,
    Return,
}

type SharedStatus = Arc<Mutex<Option<Arc<Status>>>>;

// A worker can exit while the dashboard is asleep. Publish disconnection
// before waking the UI, even if the worker thread has not returned yet.
struct Reporter<F: Fn()> {
    status: SharedStatus,
    wake: F,
}

impl<F: Fn()> Reporter<F> {
    fn publish(&self, value: Option<Status>) {
        let mut current = self.status.lock().unwrap();
        if current.as_deref() == value.as_ref() {
            return;
        }
        *current = value.map(Arc::new);
        drop(current);
        (self.wake)();
    }
}

impl<F: Fn()> Drop for Reporter<F> {
    fn drop(&mut self) {
        self.publish(None);
    }
}

pub struct Service {
    clipboard: crate::wire::Clipboard,
    status: SharedStatus,
    tx: mpsc::Sender<Command>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Service {
    pub fn start(
        link: Link,
        layout: Layout,
        share: bool,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        assert!(link.paired());
        let clipboard = link.clipboard();
        clipboard.enable(share);
        let notices = crate::clipboard::start(clipboard.clone());
        let status = Arc::new(Mutex::new(Some(Arc::new(Status::new(layout)))));
        let (tx, rx) = mpsc::channel();
        let state = status.clone();
        let worker = thread::spawn(move || {
            let reporter = Reporter {
                status: state,
                wake,
            };
            link.wake_worker();
            let mut session = Session::new(System::init(), link, layout, crate::MAC);
            let mut reported = Instant::now() - Duration::from_secs(1);
            loop {
                let start = Instant::now();
                for command in rx.try_iter() {
                    if matches!(command, Command::Stop) {
                        return;
                    }
                    session.command(command);
                }
                native::poll();
                while let Some(event) = native::next_event() {
                    session.event(event);
                }
                if !session.step() {
                    session.link.clipboard().close();
                    return;
                }
                if reported.elapsed() > Duration::from_millis(40) {
                    if let Ok(note) = notices.try_recv() {
                        session.report(match note {
                            crate::clipboard::Notice::TooLarge => "剪贴板内容太大，未同步。",
                            crate::clipboard::Notice::Unavailable => "剪贴板未能同步，请重新复制。",
                        });
                    }
                    reporter.publish(Some(session.status()));
                    reported = Instant::now();
                }
                let period = if session.ready() {
                    if !session.mac && matches!(session.role,Role::Drive(d) if d.direct.is_none()) {
                        Duration::from_millis(1)
                    } else if !matches!(session.role, Role::Local)
                        || session.hand.is_some()
                        || session.gesture.is_some()
                        || session.view.is_some()
                    {
                        Duration::from_micros(2000)
                    } else if session.idle_pointer() {
                        Duration::from_millis(8)
                    } else {
                        Duration::from_micros(3400)
                    }
                } else {
                    Duration::from_millis(15)
                };
                if let Some(d) = period.checked_sub(start.elapsed()) {
                    thread::park_timeout(d);
                }
            }
        });
        Self {
            clipboard,
            status,
            tx,
            worker: Some(worker),
        }
    }

    pub fn snapshot(&self) -> Option<Arc<Status>> {
        self.status.lock().ok()?.clone()
    }

    pub fn share_clipboard(&self, on: bool) {
        self.clipboard.enable(on);
    }

    pub fn send(&self, cmd: Command) {
        if self.tx.send(cmd).is_ok()
            && let Some(worker) = &self.worker
        {
            worker.thread().unpark();
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.clipboard.close();
        self.send(Command::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
#[test]
fn only_changed_status_and_disconnect_wake_the_dashboard() {
    use std::cell::Cell;
    let mut value = Status::new(Layout {
        mac: Edge::Left,
        options: Default::default(),
        revision: 0,
    });
    let count = Cell::new(0);
    let shared = Arc::new(Mutex::new(Some(Arc::new(value.clone()))));
    let reporter = Reporter {
        status: shared.clone(),
        wake: || {
            assert!(shared.try_lock().is_ok());
            count.set(count.get() + 1);
        },
    };
    for _ in 0..1000 {
        reporter.publish(Some(value.clone()));
    }
    assert_eq!(count.get(), 0);
    value.sharing = true;
    reporter.publish(Some(value.clone()));
    value.activity = Activity::Driving;
    reporter.publish(Some(value.clone()));
    reporter.publish(Some(value));
    assert_eq!(count.get(), 2);
    drop(reporter);
    assert!(shared.lock().unwrap().is_none());
    assert_eq!(count.get(), 3);
}
