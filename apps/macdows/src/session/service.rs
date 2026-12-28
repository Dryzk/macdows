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
    Stop,
}

#[derive(Debug, Clone, Copy)]
pub enum WindowAction {
    Recall,
    Reveal,
    Zoom,
    Return,
}

pub struct Service {
    clipboard: crate::wire::Clipboard,
    notices: mpsc::Receiver<crate::clipboard::Notice>,
    status: Arc<Mutex<Status>>,
    tx: mpsc::Sender<Command>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Service {
    pub fn start(link: Link, layout: Layout, share: bool) -> Self {
        assert!(link.paired());
        let clipboard = link.clipboard();
        clipboard.enable(share);
        let notices = crate::clipboard::start(clipboard.clone());
        let status = Arc::new(Mutex::new(Status::new(layout)));
        let (tx, rx) = mpsc::channel();
        let state = status.clone();
        let worker = thread::spawn(move || {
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
                    *state.lock().unwrap() = session.status();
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
            notices,
            status,
            tx,
            worker: Some(worker),
        }
    }

    pub fn snapshot(&self) -> Option<Status> {
        if self.worker.as_ref()?.is_finished() {
            return None;
        }
        Some(self.status.lock().ok()?.clone())
    }

    pub fn share_clipboard(&self, on: bool) {
        self.clipboard.enable(on);
    }

    pub fn sharing(&self) -> bool {
        self.clipboard.epoch().is_some()
    }

    pub fn clipboard_notice(&self) -> Option<&'static str> {
        self.notices.try_recv().ok().map(|notice| match notice {
            crate::clipboard::Notice::TooLarge => "剪贴板内容太大，未同步。",
            crate::clipboard::Notice::Unavailable => "剪贴板未能同步，请重新复制。",
        })
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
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
