use std::env;
use std::fs;
use std::io::{ErrorKind, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::Duration;

fn main() {
    let mut sentinels = String::new();
    std::io::stdin().read_to_string(&mut sentinels).unwrap();
    let mut sentinels = sentinels.lines();
    let host_ip: IpAddr = sentinels.next().unwrap().parse().unwrap();
    let host_port: u16 = sentinels.next().unwrap().parse().unwrap();
    for path in sentinels {
        let error = fs::read(path).expect_err("host sentinel is visible");
        assert_eq!(error.kind(), ErrorKind::NotFound, "{path}: {error}");
    }
    assert!(env::var_os("VIOLET_HOST_SENTINEL").is_none());
    let local_address = SocketAddr::new(host_ip, host_port);
    assert!(TcpStream::connect_timeout(&local_address, Duration::from_millis(500)).is_err());

    let ipv4 = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    let external_ipv4 = SocketAddr::new("192.0.2.1".parse().unwrap(), 9);
    assert_eq!(ipv4.connect(external_ipv4).unwrap_err().kind(), ErrorKind::NetworkUnreachable);

    let external_ipv6 = SocketAddr::new("2001:db8::1".parse().unwrap(), 9);
    match UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)) {
        Ok(socket) => assert_eq!(
            socket.connect(external_ipv6).unwrap_err().kind(),
            ErrorKind::NetworkUnreachable
        ),
        Err(error) => assert_eq!(error.kind(), ErrorKind::Unsupported),
    }

    assert!(fs::write("/candidate/program", b"mutable").is_err());
    assert!(fs::write("/unexpected", b"writable root").is_err());
    fs::write("/out/probe", b"ephemeral").unwrap();
    println!("isolated");
}
