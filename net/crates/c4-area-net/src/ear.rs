//! One ear for each port, however many listen.
//!
//! A device answers a question straight to this computer. When two sockets share a port, the system
//! gives such an answer to only one of them: the scan and the live list of the Control4 page would
//! take each other's answers, and so would the sockets of two networks. So inside this program a
//! shared port is opened once for each network, and what comes in is for everybody who listens.
use crate::sys::Nic;
use crate::target::in_net;
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

struct Heard {
    words: Arc<[u8]>,
    from: Ipv4Addr,
    /// Our address on the network whose socket got it.
    at: Ipv4Addr,
}
impl Clone for Heard {
    fn clone(&self) -> Self {
        Heard { words: self.words.clone(), ..*self }
    }
}
type Out = broadcast::Sender<Heard>;
fn channel() -> Out {
    broadcast::channel(2048).0
}

/// An open port on one network. It closes when the last one who uses it lets go of it.
pub struct Ear {
    nic: (Ipv4Addr, u8),
    socket: Arc<UdpSocket>,
    heard: Out,
    task: tokio::task::AbortHandle,
}
impl Drop for Ear {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Ear {
    /// A port of our own. Only what is sent to us comes in: the answers.
    pub fn own(nic: &Nic) -> io::Result<Arc<Ear>> {
        Ear::new(nic, None, channel())
    }

    fn new(nic: &Nic, group: Option<(Ipv4Addr, u16)>, heard: Out) -> io::Result<Arc<Ear>> {
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        if group.is_some() {
            s.set_reuse_address(true)?;
            #[cfg(unix)]
            let _ = s.set_reuse_port(true);
        }
        s.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, group.map_or(0, |g| g.1)).into())?;
        s.set_multicast_if_v4(&nic.ip)?;
        s.set_multicast_ttl_v4(4)?;
        let _ = s.set_broadcast(true);
        let _ = s.set_multicast_loop_v4(true);
        // Only what comes in on this network. Otherwise the sockets of all networks hear everything.
        crate::sys::limit_multicast_to_net(&s);
        if let Some((group, _)) = group {
            s.join_multicast_v4(&group, &nic.ip)?;
        }
        s.set_nonblocking(true)?;
        let socket = Arc::new(UdpSocket::from_std(s.into())?);
        let (s, tx, at) = (socket.clone(), heard.clone(), nic.ip);
        let task = tokio::spawn(async move {
            let mut b = vec![0; 65_536];
            loop {
                match s.recv_from(&mut b).await {
                    Ok((n, from)) => {
                        if let IpAddr::V4(from) = from.ip() {
                            let _ = tx.send(Heard { words: b[..n].into(), from, at });
                        }
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
                }
            }
        });
        Ok(Arc::new(Ear { nic: (nic.ip, nic.prefix), socket, heard, task: task.abort_handle() }))
    }

    pub async fn say(&self, words: &[u8], to: SocketAddrV4) {
        let _ = self.socket.send_to(words, to).await;
    }

    /// From now on, what comes in on this network.
    pub fn listen(&self) -> Listening {
        Listening { heard: self.heard.subscribe(), only: Some(self.nic) }
    }
    /// From now on, what comes in on every network where this port is open.
    pub fn listen_everywhere(&self) -> Listening {
        Listening { heard: self.heard.subscribe(), only: None }
    }
}

pub struct Listening {
    heard: broadcast::Receiver<Heard>,
    only: Option<(Ipv4Addr, u8)>,
}
impl Listening {
    /// The next message, and who sent it. Nothing when the port is closed.
    pub async fn next(&mut self) -> Option<(Arc<[u8]>, Ipv4Addr)> {
        loop {
            match self.heard.recv().await {
                // The socket of another network may have got the answer of a device on this one.
                Ok(h) if self.only.is_none_or(|(ip, prefix)| h.at == ip || in_net(h.from, ip, prefix)) => return Some((h.words, h.from)),
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return None,
            }
        }
    }
}

struct Port {
    heard: Out,
    open: HashMap<Ipv4Addr, Weak<Ear>>,
}

/// The shared ports that are open now.
#[derive(Default)]
pub struct Ears(Mutex<HashMap<u16, Port>>);
impl Ears {
    /// Hear a multicast group on one network. Other programs may listen there too, when they share the port.
    pub fn open(&self, nic: &Nic, group: Ipv4Addr, port: u16) -> io::Result<Arc<Ear>> {
        let mut all = self.0.lock().unwrap();
        let p = all.entry(port).or_insert_with(|| Port { heard: channel(), open: HashMap::new() });
        if let Some(e) = p.open.get(&nic.ip).and_then(Weak::upgrade) {
            return Ok(e);
        }
        let e = Ear::new(nic, Some((group, port)), p.heard.clone())?;
        p.open.retain(|_, e| e.strong_count() > 0);
        p.open.insert(nic.ip, Arc::downgrade(&e));
        Ok(e)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);

    /// This computer is every address that begins with 127: enough for a few pretend networks.
    fn net(n: u8) -> Nic {
        Nic { ip: Ipv4Addr::new(127, 0, n, 1), prefix: 24, ..Default::default() }
    }
    fn free_port() -> u16 {
        std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port()
    }
    async fn all(l: &mut Listening) -> Vec<Ipv4Addr> {
        let mut out = vec![];
        while let Ok(Some((words, from))) = tokio::time::timeout(Duration::from_millis(400), l.next()).await {
            assert_eq!(&words[..], b"I am here");
            out.push(from);
        }
        out.sort();
        out
    }

    #[tokio::test]
    async fn nobody_takes_the_answers_of_another() {
        let (ears, port) = (Ears::default(), free_port());
        let (a, again) = (ears.open(&net(1), GROUP, port).unwrap(), ears.open(&net(1), GROUP, port).unwrap());
        assert!(Arc::ptr_eq(&a, &again), "one network, one socket");
        let b = ears.open(&net(2), GROUP, port).unwrap();
        let (mut scan, mut other_scan, mut second_net, mut live) = (a.listen(), again.listen(), b.listen(), a.listen_everywhere());
        // Which of the two sockets gets an answer is up to the system. With this many both get some.
        let devices: Vec<Ipv4Addr> = (1..3).flat_map(|n| (10..30).map(move |i| Ipv4Addr::new(127, 0, n, i))).collect();
        for d in &devices {
            let to = Ipv4Addr::new(127, 0, d.octets()[2], 1);
            std::net::UdpSocket::bind((*d, 0)).unwrap().send_to(b"I am here", (to, port)).unwrap();
        }
        let of = |n: u8| devices.iter().copied().filter(|d| d.octets()[2] == n).collect::<Vec<_>>();
        for l in [&mut scan, &mut other_scan] {
            let got = all(l).await;
            assert!(of(1).iter().all(|d| got.contains(d)), "every device of its own network: {got:?}");
        }
        let got = all(&mut second_net).await;
        assert!(of(2).iter().all(|d| got.contains(d)), "{got:?}");
        assert_eq!(all(&mut live).await, devices, "everything once");
    }

    #[tokio::test]
    async fn the_port_is_free_again() {
        let (ears, port) = (Ears::default(), free_port());
        let e = ears.open(&net(1), GROUP, port).unwrap();
        assert!(std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).is_err());
        drop(e);
        for _ in 0..250 {
            if std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the port is still taken");
    }
}
