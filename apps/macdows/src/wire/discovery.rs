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

pub fn discover() -> Receiver<Ipv4Addr> {
    let (tx, rx) = mpsc::sync_channel(8);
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
            let Ok(s) = UdpSocket::bind("0.0.0.0:0") else {
                return;
            };
            let _ = s.set_broadcast(true);
            let _ = s.set_read_timeout(Some(Duration::from_millis(1200)));
            let mut buf = [0; 64];
            loop {
                for dest in networks().iter().filter_map(|n| n.broadcast) {
                    let _ = s.send_to(PROBE, (dest, PORT));
                }
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(1) {
                    let Ok((n, SocketAddr::V4(addr))) = s.recv_from(&mut buf) else {
                        break;
                    };
                    if lan(*addr.ip()) && addr.port() == PORT && &buf[..n] == ANSWER {
                        let _ = tx.try_send(*addr.ip());
                    }
                }
                thread::sleep(Duration::from_secs(2));
            }
        }
    });
    rx
}

pub fn listen() -> io::Result<Receiver<std::result::Result<Link, String>>> {
    let sock = TcpListener::bind(("0.0.0.0", PORT))?;
    let (tx, rx) = mpsc::sync_channel(0);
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
