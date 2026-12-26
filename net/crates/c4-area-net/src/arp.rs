//! Asking the wire itself who has an address. It needs a right that an ordinary user does not
//! have, so the scan uses it only where it is allowed; everywhere else the computer's own
//! neighbour table does the same job. Only this way is sure to see two devices on one address.
use crate::sys::Nic;
use std::io;
use std::net::Ipv4Addr;

#[cfg(not(target_os = "linux"))]
pub struct Arp;
#[cfg(not(target_os = "linux"))]
impl Arp {
    pub fn open(_: &Nic) -> io::Result<Arp> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn ask(&self, _: Ipv4Addr) {}
    pub async fn heard(&self) -> Option<(Ipv4Addr, String)> {
        std::future::pending().await
    }
}

#[cfg(target_os = "linux")]
pub struct Arp {
    fd: tokio::io::unix::AsyncFd<socket2::Socket>,
    index: i32,
    mac: [u8; 6],
    ip: Ipv4Addr,
}
#[cfg(target_os = "linux")]
impl Arp {
    pub fn open(nic: &Nic) -> io::Result<Arp> {
        use socket2::{Domain, Protocol, Socket, Type};
        use std::os::fd::AsRawFd;
        let mac = crate::vendor::digits(&nic.mac);
        let mac: [u8; 6] = hex::decode(mac).ok().and_then(|m| m.try_into().ok()).ok_or(io::ErrorKind::InvalidInput)?;
        let proto = (libc::ETH_P_ARP as u16).to_be();
        let s = Socket::new(Domain::PACKET, Type::DGRAM, Some(Protocol::from(proto as i32)))?;
        s.set_nonblocking(true)?;
        let name = std::ffi::CString::new(nic.system.as_str()).map_err(io::Error::other)?;
        // SAFETY: a valid C string; the address struct is filled before its size is given.
        let index = unsafe {
            let index = libc::if_nametoindex(name.as_ptr()) as i32;
            if index == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut a: libc::sockaddr_ll = std::mem::zeroed();
            a.sll_family = libc::AF_PACKET as u16;
            a.sll_protocol = proto;
            a.sll_ifindex = index;
            if libc::bind(s.as_raw_fd(), (&raw const a).cast(), size_of_val(&a) as u32) < 0 {
                return Err(io::Error::last_os_error());
            }
            index
        };
        // SAFETY: the socket is owned by this struct and stays open as long as it is registered.
        let fd = unsafe { tokio::io::unix::AsyncFd::register(s) }.map_err(io::Error::from)?;
        Ok(Arp { fd, index, mac, ip: nic.ip })
    }
    pub fn ask(&self, ip: Ipv4Addr) {
        use std::os::fd::AsRawFd;
        let mut p = vec![0, 1, 8, 0, 6, 4, 0, 1];
        p.extend_from_slice(&self.mac);
        p.extend_from_slice(&self.ip.octets());
        p.extend_from_slice(&[0; 6]);
        p.extend_from_slice(&ip.octets());
        // SAFETY: the packet and the address live through the call.
        unsafe {
            let mut a: libc::sockaddr_ll = std::mem::zeroed();
            a.sll_family = libc::AF_PACKET as u16;
            a.sll_protocol = (libc::ETH_P_ARP as u16).to_be();
            a.sll_ifindex = self.index;
            a.sll_halen = 6;
            a.sll_addr[..6].fill(0xFF);
            libc::sendto(self.fd.get_ref().as_raw_fd(), p.as_ptr().cast(), p.len(), 0, (&raw const a).cast(), size_of_val(&a) as u32);
        }
    }
    /// The next device that said which address it has.
    pub async fn heard(&self) -> Option<(Ipv4Addr, String)> {
        use std::io::Read;
        loop {
            let mut g = self.fd.readable().await.ok()?;
            let mut b = [0u8; 128];
            let Ok(r) = g.try_io(|s| (&mut &*s.get_ref()).read(&mut b)) else { continue };
            if let Some(x) = b.get(..r.ok()?).and_then(reply) {
                return Some(x);
            }
        }
    }
}
/// Address and MAC out of an ARP message; questions tell who is asking as well.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn reply(b: &[u8]) -> Option<(Ipv4Addr, String)> {
    if b.len() < 28 || b[..6] != [0, 1, 8, 0, 6, 4] {
        return None;
    }
    let ip = Ipv4Addr::new(b[14], b[15], b[16], b[17]);
    (!ip.is_unspecified() && b[8..14] != [0; 6]).then(|| (ip, crate::vendor::mac_text(&b[8..14])))
}
