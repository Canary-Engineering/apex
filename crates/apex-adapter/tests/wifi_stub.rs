use std::time::Duration;

use apex_adapter::wifi::WifiAdapter;
use apex_transport::Transport;
use bytes::Bytes;

#[tokio::test]
async fn discover_returns_empty_for_wifi_stub() {
    let adapter = WifiAdapter::new();
    let found = adapter.discover().await.unwrap();
    assert!(found.is_empty());
}

#[tokio::test]
async fn connect_returns_pending_re_error_for_wifi_stub() {
    let mut adapter = WifiAdapter::new();
    let err = adapter.connect().await.unwrap_err();
    assert!(
        err.to_string().contains("not yet implemented"),
        "unexpected error: {err}"
    );
    assert!(!adapter.is_connected());
}

#[tokio::test]
async fn send_receive_returns_pending_re_error_for_wifi_stub() {
    let adapter = WifiAdapter::new();
    let err = adapter
        .send_receive(&Bytes::from_static(&[0x10, 0x02]), Duration::from_secs(1))
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("not yet implemented"),
        "unexpected error: {err}"
    );
}

#[tokio::test]
async fn send_returns_pending_re_error_for_wifi_stub() {
    let adapter = WifiAdapter::new();
    let err = adapter
        .send(&Bytes::from_static(&[0x3E, 0x80]))
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("not yet implemented"),
        "unexpected error: {err}"
    );
}

