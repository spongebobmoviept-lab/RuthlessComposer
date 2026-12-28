//! Ping and trace without special rights. Linux and Mac let an ordinary user open an ICMP
//! "datagram" socket; Windows has its own call for it.
#[cfg(unix)]
use rand::RngExt as _;
use std::collections::HashMap;
use std::io;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const SIZE: usize = 40;

fn checksum(b: &[u8]) -> u16 {
    let mut s: u32 = b.chunks(2).map(|c| u32::from(c[0]) << 8 | u32::from(*c.get(1).unwrap_or(&0))).sum();
    while s > 0xFFFF {
        s = (s >> 16) + (s & 0xFFFF);
    }
    !(s as u16)
}

/// An echo request.
#[cfg_attr(windows, allow(dead_code))]
fn echo(id: u16, seq: u16) -> [u8; SIZE] {
    let mut p = [0u8; SIZE];
    p[0] = 8;
    p[4..6].copy_from_slice(&id.to_be_bytes());
    p[6..8].copy_from_slice(&seq.to_be_bytes());
    for (i, b) in p[8..].iter_mut().enumerate() {
        *b = b'a' + (i % 23) as u8;
    }
    let sum = checksum(&p);
    p[2..4].copy_from_slice(&sum.to_be_bytes());
    p
}

/// The ICMP part of what was received (a Mac puts the IP header in front).
#[cfg_attr(windows, allow(dead_code))]
fn body(b: &[u8]) -> &[u8] {
    if b.len() > 20 && b[0] >> 4 == 4 { b.get((b[0] & 15) as usize * 4..).unwrap_or(&[]) } else { b }
}

type Waiting = Arc<Mutex<HashMap<u16, (Ipv4Addr, oneshot::Sender<Instant>)>>>;

/// One socket for every ping of the program.
pub struct Pinger {
    #[cfg(unix)]
    socket: Arc<tokio::net::UdpSocket>,
    #[cfg_attr(windows, allow(dead_code))]
    waiting: Waiting,
    seq: AtomicU16,
    #[cfg_attr(windows, allow(dead_code))]
    id: u16,
    reader: tokio::task::JoinHandle<()>,
}
impl Drop for Pinger {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

#[cfg(unix)]
fn icmp_socket() -> io::Result<socket2::Socket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::ICMPV4)).map_err(|e| match e.kind() {
        io::ErrorKind::PermissionDenied => io::Error::new(e.kind(), "This computer does not let a normal program send a ping."),
        _ => e,
    })?;
    s.set_nonblocking(true)?;
    Ok(s)
}

impl Pinger {
    /// Must be called on the worker threads. Fails when this computer does not allow it.
    #[cfg(unix)]
    pub fn open() -> io::Result<Pinger> {
        let s = icmp_socket()?;
        let _ = s.set_recv_buffer_size(1 << 20);
        let socket = Arc::new(tokio::net::UdpSocket::from_std(s.into())?);
        let waiting: Waiting = Arc::default();
        let (rx, w) = (socket.clone(), waiting.clone());
        let id = rand::rng().random();
        let reader = tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            loop {
                let Ok((n, from)) = rx.recv_from(&mut buf).await else {
                    // "No route" and the like land here; the ping they belong to just gets no answer.
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    continue;
                };
                let now = Instant::now();
                let b = body(&buf[..n]);
                if b.len() < 8 || b[0] != 0 {
                    continue;
                }
                let seq = u16::from_be_bytes([b[6], b[7]]);
                let mut w = w.lock().unwrap();
                if w.get(&seq).is_some_and(|(ip, _)| std::net::IpAddr::V4(*ip) == from.ip()) {
                    let _ = w.remove(&seq).unwrap().1.send(now);
                }
            }
        });
        Ok(Pinger { socket, waiting, seq: AtomicU16::new(1), id, reader })
    }
    #[cfg(windows)]
    pub fn open() -> io::Result<Pinger> {
        Ok(Pinger { waiting: Arc::default(), seq: AtomicU16::new(1), id: 0, reader: tokio::spawn(async {}) })
    }

    /// Milliseconds until the answer, or `None`.
    #[cfg(unix)]
    pub async fn ping(&self, ip: Ipv4Addr, limit: Duration) -> Option<f32> {
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.waiting.lock().unwrap().insert(seq, (ip, tx));
        let sent = Instant::now();
        let ok = self.socket.send_to(&echo(self.id, seq), (ip, 0)).await;
        let r = match ok {
            Ok(_) => tokio::time::timeout(limit, rx).await.ok().and_then(Result::ok),
            Err(_) => None,
        };
        self.waiting.lock().unwrap().remove(&seq);
        r.map(|at| (at - sent).as_secs_f32() * 1000.0)
    }
    #[cfg(windows)]
    pub async fn ping(&self, ip: Ipv4Addr, limit: Duration) -> Option<f32> {
        self.seq.fetch_add(1, Ordering::Relaxed);
        match tokio::task::spawn_blocking(move || hop(ip, 128, limit)).await.ok()? {
            Hop::Arrived(ms) => Some(ms),
            _ => None,
        }
    }
}

/// What came back from one probe with a limited number of hops.
#[derive(Clone, Debug, PartialEq)]
pub enum Hop {
    /// It reached the target.
    Arrived(f32),
    /// This router on the way answered.
    Router(Ipv4Addr, f32),
    /// Nobody can get there from this router.
    Refused(Ipv4Addr, f32),
    Silent,
}

/// Send one echo that may only pass `ttl` routers. Blocks: run it with `spawn_blocking`.
#[cfg(target_os = "linux")]
pub fn hop(ip: Ipv4Addr, ttl: u8, limit: Duration) -> Hop {
    use std::os::fd::AsRawFd;
    let send = || -> io::Result<socket2::Socket> {
        let s = icmp_socket()?;
        s.set_ttl_v4(ttl as u32)?;
        let on: libc::c_int = 1;
        // SAFETY: the socket is open and `on` lives through the call.
        unsafe {
            libc::setsockopt(s.as_raw_fd(), libc::IPPROTO_IP, libc::IP_RECVERR, (&raw const on).cast(), size_of_val(&on) as u32)
        };
        s.send_to(&echo(1, ttl as u16), &std::net::SocketAddrV4::new(ip, 0).into())?;
        Ok(s)
    };
    let start = Instant::now();
    let Ok(s) = send() else { return Hop::Silent };
    let fd = s.as_raw_fd();
    loop {
        let left = limit.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Hop::Silent;
        }
        let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd.
        if unsafe { libc::poll(&mut p, 1, left.as_millis().max(1) as i32) } <= 0 {
            return Hop::Silent;
        }
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        if let Some((from, kind)) = error_queue(fd) {
            return if kind == 11 { Hop::Router(from, ms) } else { Hop::Refused(from, ms) };
        }
        let mut b = [std::mem::MaybeUninit::<u8>::uninit(); 512];
        if let Ok((n, _)) = s.recv_from(&mut b)
            && n >= 8
        {
            // SAFETY: the first n bytes were written by the kernel.
            if unsafe { b[0].assume_init() } == 0 {
                return Hop::Arrived(ms);
            }
        }
    }
}

/// The router that sent an ICMP error back, and the kind of the error.
#[cfg(target_os = "linux")]
fn error_queue(fd: i32) -> Option<(Ipv4Addr, u8)> {
    // SAFETY: every pointer in `msg` points to a local buffer of the length given with it, and
    // the control messages are walked with the libc macros over what the kernel filled in.
    unsafe {
        let mut data = [0u8; 256];
        let mut control = [0u64; 64];
        let mut name: libc::sockaddr_in = std::mem::zeroed();
        let mut iov = libc::iovec { iov_base: data.as_mut_ptr().cast(), iov_len: data.len() };
        let mut msg: libc::msghdr = std::mem::zeroed();
        msg.msg_name = (&raw mut name).cast();
        msg.msg_namelen = size_of_val(&name) as u32;
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = size_of_val(&control) as _;
        if libc::recvmsg(fd, &mut msg, libc::MSG_ERRQUEUE | libc::MSG_DONTWAIT) < 0 {
            return None;
        }
        let mut c = libc::CMSG_FIRSTHDR(&msg);
        while !c.is_null() {
            if (*c).cmsg_level == libc::IPPROTO_IP && (*c).cmsg_type == libc::IP_RECVERR {
                let e = libc::CMSG_DATA(c).cast::<libc::sock_extended_err>();
                let err = e.read_unaligned();
                if err.ee_origin == libc::SO_EE_ORIGIN_ICMP {
                    let from = e.add(1).cast::<libc::sockaddr_in>().read_unaligned();
                    return Some((Ipv4Addr::from(u32::from_be(from.sin_addr.s_addr)), err.ee_type));
                }
            }
            c = libc::CMSG_NXTHDR(&msg, c);
        }
        None
    }
}

/// Mac: the errors of the routers come in on the same socket. Never run by its author on a Mac.
#[cfg(all(unix, not(target_os = "linux")))]
pub fn hop(ip: Ipv4Addr, ttl: u8, limit: Duration) -> Hop {
    let start = Instant::now();
    let send = || -> io::Result<std::net::UdpSocket> {
        let s = icmp_socket()?;
        s.set_nonblocking(false)?;
        s.set_ttl_v4(ttl as u32)?;
        s.send_to(&echo(1, ttl as u16), &std::net::SocketAddrV4::new(ip, 0).into())?;
        Ok(s.into())
    };
    let Ok(s) = send() else { return Hop::Silent };
    let mut buf = [0u8; 1024];
    loop {
        let left = limit.saturating_sub(start.elapsed());
        if left.is_zero() || s.set_read_timeout(Some(left)).is_err() {
            return Hop::Silent;
        }
        let Ok((n, from)) = s.recv_from(&mut buf) else { return Hop::Silent };
        let std::net::IpAddr::V4(from) = from.ip() else { continue };
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        match body(&buf[..n]).first() {
            Some(0) => return Hop::Arrived(ms),
            Some(11) => return Hop::Router(from, ms),
            Some(3) => return Hop::Refused(from, ms),
            _ => {}
        }
    }
}

/// Windows: the system's own echo call. Never run by its author on Windows.
#[cfg(windows)]
pub fn hop(ip: Ipv4Addr, ttl: u8, limit: Duration) -> Hop {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    let data = [b'a'; 32];
    let opts = IP_OPTION_INFORMATION { Ttl: ttl, Tos: 0, Flags: 0, OptionsSize: 0, OptionsData: std::ptr::null_mut() };
    let mut reply = [0u64; 64];
    // SAFETY: the buffers live through the call and their sizes are given with them.
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE {
            return Hop::Silent;
        }
        let start = Instant::now();
        let n = IcmpSendEcho(
            h,
            u32::from_ne_bytes(ip.octets()),
            data.as_ptr().cast(),
            data.len() as u16,
            &opts,
            reply.as_mut_ptr().cast(),
            size_of_val(&reply) as u32,
            limit.as_millis() as u32,
        );
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        IcmpCloseHandle(h);
        if n == 0 {
            return Hop::Silent;
        }
        let r = reply.as_ptr().cast::<ICMP_ECHO_REPLY>().read_unaligned();
        let from = Ipv4Addr::from(r.Address.to_ne_bytes());
        match r.Status {
            0 => Hop::Arrived(ms),
            11013 | 11014 => Hop::Router(from, ms),
            11002..=11005 => Hop::Refused(from, ms),
            _ => Hop::Silent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_of_a_correct_message_is_zero() {
        let p = echo(0x1234, 7);
        assert_eq!(checksum(&p), 0);
        assert_eq!((p[0], p[7]), (8, 7));
        let mut with_header = vec![0x45u8; 20];
        with_header.extend_from_slice(&p);
        assert_eq!(body(&with_header), &p);
    }

    #[tokio::test]
    async fn pings_this_computer() {
        let p = Pinger::open().unwrap();
        let me = Ipv4Addr::LOCALHOST;
        // Two pings at once, both to this computer. (Only 127.0.0.1 is loopback on macOS, not all of
        // 127.0.0.0/8 as on Linux, so both use it: this still exercises two concurrent answers.)
        let (a, b) = tokio::join!(p.ping(me, Duration::from_secs(1)), p.ping(me, Duration::from_secs(1)));
        assert!(a.unwrap() < 500.0 && b.is_some());
        assert!(p.waiting.lock().unwrap().is_empty());
        assert!(matches!(tokio::task::spawn_blocking(move || hop(me, 5, Duration::from_secs(1))).await.unwrap(), Hop::Arrived(_)));
    }
}
