use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use apex_adapter::wifi::WifiAdapter;
use apex_transport::ConnectionType;
use apex_transport::Transport;
use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test]
async fn discover_returns_adapter_info() {
    let adapter = WifiAdapter::new();
    let found = adapter.discover().await.unwrap();
    assert_eq!(found.len(), 1);
    assert!(matches!(
        found[0].connection_type,
        ConnectionType::Wifi { .. }
    ));
    if let ConnectionType::Wifi { address, port } = found[0].connection_type {
        assert_eq!(address, IpAddr::V4(Ipv4Addr::new(192, 168, 4, 1)));
        assert_eq!(port, apex_adapter::wifi::WIFI_DEFAULT_PORT);
    }
}

fn build_hsfz_frame(ty: u16, src: u8, dst: u8, payload: &[u8]) -> Vec<u8> {
    let len = (payload.len() + 2) as u32;
    let mut out = Vec::with_capacity(4 + 2 + 2 + payload.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&ty.to_be_bytes());
    out.push(src);
    out.push(dst);
    out.extend_from_slice(payload);
    out
}

async fn read_hsfz_frame(stream: &mut tokio::net::TcpStream) -> (u16, u8, u8, Vec<u8>) {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await.unwrap();
    let len = u32::from_be_bytes(len_buf) as usize;

    let mut ty_buf = [0u8; 2];
    stream.read_exact(&mut ty_buf).await.unwrap();
    let ty = u16::from_be_bytes(ty_buf);

    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await.unwrap();
    let src = body[0];
    let dst = body[1];
    let payload = body[2..].to_vec();
    (ty, src, dst, payload)
}

#[tokio::test]
async fn wifi_send_receive_ignores_echo_and_returns_message() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();

        // Client -> server request
        let (ty, src, dst, payload) = read_hsfz_frame(&mut sock).await;
        assert_eq!(ty, 0x0001);
        assert_eq!(src, 0xF4);
        assert_eq!(dst, 0x10);
        assert_eq!(payload, vec![0x22, 0xF1, 0x90]);

        // Echo/ack (ignored by client)
        let echo = build_hsfz_frame(0x0002, dst, src, &[]);
        sock.write_all(&echo).await.unwrap();

        // Actual diagnostic response
        let resp = build_hsfz_frame(0x0001, dst, src, b"\x62\xF1\x90WBAXXXXXXXXXXXXX");
        sock.write_all(&resp).await.unwrap();
    });

    let ip = match addr.ip() {
        std::net::IpAddr::V4(v4) => IpAddr::V4(v4),
        std::net::IpAddr::V6(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
    };
    let mut adapter = WifiAdapter::new_with(ip)
        .with_port(addr.port())
        .with_logical_addrs(0xF4, 0x10);
    adapter.connect().await.unwrap();

    let req = Bytes::from_static(b"\x22\xF1\x90");
    let resp = adapter
        .send_receive(&req, Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(resp.as_ref(), b"\x62\xF1\x90WBAXXXXXXXXXXXXX");

    server.await.unwrap();
}

#[tokio::test]
async fn wifi_send_receive_handles_uds_response_pending() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();

        let (_ty, src, dst, _payload) = read_hsfz_frame(&mut sock).await;

        // Response pending (NRC 0x78)
        let pending = build_hsfz_frame(0x0001, dst, src, b"\x7F\x10\x78");
        sock.write_all(&pending).await.unwrap();

        // Final response
        let final_resp = build_hsfz_frame(0x0001, dst, src, b"\x50\x02");
        sock.write_all(&final_resp).await.unwrap();
    });

    let ip = match addr.ip() {
        std::net::IpAddr::V4(v4) => IpAddr::V4(v4),
        std::net::IpAddr::V6(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
    };
    let mut adapter = WifiAdapter::new_with(ip)
        .with_port(addr.port())
        .with_logical_addrs(0xF4, 0x10);
    adapter.connect().await.unwrap();

    let req = Bytes::from_static(b"\x10\x02");
    let resp = adapter
        .send_receive(&req, Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(resp.as_ref(), b"\x50\x02");

    server.await.unwrap();
}
