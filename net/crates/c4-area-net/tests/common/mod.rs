#![allow(dead_code)]
use c4_ctx::{Ctx, CtxConfig, Value};
use std::path::PathBuf;

pub fn house() -> bool {
    std::env::var("C4NET_HOUSE").is_ok()
}
pub struct Bench {
    pub ctx: Ctx,
    pub dir: PathBuf,
}
impl Bench {
    pub fn new(name: &str) -> Bench {
        let dir = std::env::temp_dir().join(format!("c4net-{name}-{}", std::process::id()));
        Bench { ctx: Ctx::new(CtxConfig { data_dir: dir.clone(), ..Default::default() }), dir }
    }
    pub async fn run(&self, op: &str, args: Value) -> Result<Value, c4_ctx::AreaError> {
        c4_area_net::dispatch(op, args, &self.ctx).await
    }
    pub async fn ok(&self, op: &str, args: Value) -> Value {
        self.run(op, args).await.unwrap_or_else(|e| panic!("{op}: {e:?}"))
    }
}
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Hands out one made-up address, to one question. Nothing: this user may not.
pub fn dhcp_server(last: u8) -> Option<tokio::task::JoinHandle<()>> {
    let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None).unwrap();
    s.set_reuse_address(true).unwrap();
    s.set_broadcast(true).unwrap();
    s.set_nonblocking(true).unwrap();
    s.bind(&std::net::SocketAddrV4::new(std::net::Ipv4Addr::UNSPECIFIED, 67).into()).ok()?;
    let s = tokio::net::UdpSocket::from_std(s.into()).unwrap();
    Some(tokio::spawn(async move {
        let mut q = [0u8; 600];
        let _ = s.recv_from(&mut q).await;
        let mut a = q[..240].to_vec();
        a[0] = 2;
        a[16..20].copy_from_slice(&[10, 77, 0, 200 + last]);
        a.extend([53, 1, 2, 1, 4, 255, 255, 255, 0, 54, 4, 10, 77, 0, last, 3, 4, 10, 77, 0, last, 6, 4, 10, 77, 0, last, 51, 4, 0, 0, 14, 16, 255]);
        let _ = s.send_to(&a, "255.255.255.255:68").await;
    }))
}
