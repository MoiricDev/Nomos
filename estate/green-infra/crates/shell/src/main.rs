use boundary::BufPool;
use green_core::CoreEngine;
use green_core::aspects::MetricsAspect;
use shell::driver::DataplaneDriver;
use shell::key_store::KeyStore;
use shell::udp_io::UdpIo;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind_addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 0);
    let udp = UdpIo::bind(bind_addr).await?;
    let engine = CoreEngine::new_with_aspect(MetricsAspect::default(), 1360, [0u8; 32], 0);
    let pool = BufPool::new(128, 16);
    let keys = KeyStore::new();
    let driver = DataplaneDriver::new(engine, pool, keys, udp);

    let shutdown = CancellationToken::new();
    let stopper = shutdown.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        stopper.cancel();
    });

    driver.run_until(shutdown).await?;
    Ok(())
}
