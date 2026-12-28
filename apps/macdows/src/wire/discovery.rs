//! Local interface selection and peer discovery.

use super::*;

fn networks() -> Vec<if_addrs::Ifv4Addr> {
    let mut nets: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| {
            let up = i.is_oper_up();
            let if_addrs::IfAddr::V4(a) = i.addr else {
                return None;
            };
            if !lan(a.ip) || i.is_p2p || a.prefixlen >= 31 {
                return None;
            }
            let name = i.name.to_lowercase();
            let virtual_device = ["vmware", "vethernet", "virtualbox", "docker"]
                .iter()
                .any(|v| name.contains(v));
            Some((
                (
                    !up,
                    a.ip.is_link_local(),
                    virtual_device,
                    a.ip.octets()[3] == 1,
                ),
                a,
            ))
        })
        .collect();
    nets.sort_by_key(|e| e.0);
    nets.into_iter().map(|e| e.1).collect()
}

pub fn local_ip() -> String {
    networks()
        .first()
        .map(|a| a.ip.to_string())
        .unwrap_or_else(|| "未接入局域网".to_owned())
}

pub fn lan(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

#[derive(Debug, PartialEq, Eq)]
pub enum NetworkChange {
    Local(String),
    Peer(Ipv4Addr),
}

// One broadcast can receive the same answer on several adapters. Only a
// change to what is visible in the dashboard should wake its renderer.
#[derive(Default)]
struct NetworkList {
    local: Option<String>,
    peers: Vec<Ipv4Addr>,
}

impl NetworkList {
    fn changed(&mut self, event: &NetworkChange) -> bool {
        match event {
            NetworkChange::Local(ip) if self.local.as_ref() != Some(ip) => {
                self.local = Some(ip.clone());
                true
            }
            NetworkChange::Peer(ip) if self.peers.len() < 16 && !self.peers.contains(ip) => {
                self.peers.push(*ip);
                true
            }
            _ => false,
        }
    }
}

pub fn discover(wake: impl Fn() + Send + 'static) -> Receiver<NetworkChange> {
    let (tx, rx) = mpsc::sync_channel(20);
    thread::spawn(move || {
        if cfg!(target_os = "macos") {
            let Ok(s) = UdpSocket::bind(("0.0.0.0", PORT)) else {
                return;
            };
            let mut buf = [0; 64];
            while let Ok((n, SocketAddr::V4(addr))) = s.recv_from(&mut buf) {
                if lan(*addr.ip()) && &buf[..n] == PROBE {
                    let _ = s.send_to(ANSWER, addr);
                }
            }
        } else {
            let mut list = NetworkList::default();
            let mut publish = |event: NetworkChange| {
                if list.changed(&event) {
                    if tx.send(event).is_err() {
                        return false;
                    }
                    wake();
                }
                true
            };
            let s = UdpSocket::bind("0.0.0.0:0").ok();
            if let Some(s) = &s {
                let _ = s.set_broadcast(true);
                let _ = s.set_read_timeout(Some(Duration::from_millis(1200)));
            }
            let mut buf = [0; 64];
            loop {
                let adapters = networks();
                let local = adapters
                    .first()
                    .map(|n| n.ip.to_string())
                    .unwrap_or_else(|| "未接入局域网".to_owned());
                if !publish(NetworkChange::Local(local)) {
                    return;
                }
                let Some(s) = &s else {
                    return;
                };
                for dest in adapters.iter().filter_map(|n| n.broadcast) {
                    let _ = s.send_to(PROBE, (dest, PORT));
                }
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(1) {
                    let Ok((n, SocketAddr::V4(addr))) = s.recv_from(&mut buf) else {
                        break;
                    };
                    if lan(*addr.ip())
                        && addr.port() == PORT
                        && &buf[..n] == ANSWER
                        && !publish(NetworkChange::Peer(*addr.ip()))
                    {
                        return;
                    }
                }
                thread::sleep(Duration::from_secs(2));
            }
        }
    });
    rx
}

#[cfg(test)]
#[test]
fn repeated_announcements_do_not_wake_a_static_dashboard() {
    let mut list = NetworkList::default();
    let here = NetworkChange::Local("192.0.2.1".into());
    let peer = NetworkChange::Peer(Ipv4Addr::new(192, 0, 2, 2));
    assert!(list.changed(&here) && list.changed(&peer));
    for _ in 0..1000 {
        assert!(!list.changed(&here) && !list.changed(&peer));
    }
    assert!(list.changed(&NetworkChange::Local("192.0.2.3".into())));
}

pub fn listen(
    wake: impl Fn() + Send + 'static,
) -> io::Result<Receiver<std::result::Result<Link, String>>> {
    let sock = TcpListener::bind(("0.0.0.0", PORT))?;
    // Queue before waking the UI. A rendezvous channel cannot wake a
    // dashboard that has stopped rendering while in the menu bar.
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        for stream in sock.incoming().flatten() {
            let Ok(SocketAddr::V4(peer)) = stream.peer_addr() else {
                continue;
            };
            if !lan(*peer.ip()) {
                continue;
            }
            let result = Link::open(stream, Some(&sock))
                .map_err(|_| "无法建立连接，请在另一端重新发起配对".into());
            if tx.send(result).is_err() {
                break;
            }
            wake();
        }
    });
    Ok(rx)
}

pub fn dial(ip: Ipv4Addr) -> Receiver<std::result::Result<Link, String>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = TcpStream::connect_timeout(&(ip, PORT).into(), Duration::from_secs(4))
            .map_err(|_| "连接失败，请检查 Mac 地址、局域网和防火墙".to_string())
            .and_then(|s| {
                Link::open(s, None).map_err(|_| "配对失败，请在 Mac 端检查是否已有连接".into())
            });
        let _ = tx.send(result);
    });
    rx
}
