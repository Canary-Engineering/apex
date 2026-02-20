#![cfg(not(feature = "serial"))]

use std::time::Duration;

use apex_adapter::ftdi::FtdiAdapter;
use apex_transport::Transport;
use bytes::Bytes;

#[tokio::test]
async fn discover_returns_empty_without_serial_feature() {
    let adapter = FtdiAdapter::new();
    let found = adapter.discover().await.unwrap();
    assert!(found.is_empty());
}

#[tokio::test]
async fn connect_returns_error_without_serial_feature() {
    let mut adapter = FtdiAdapter::new();
    let err = adapter.connect().await.unwrap_err();
    assert!(
        err.to_string().contains("requires 'serial' feature"),
        "unexpected error: {err}"
    );
    assert!(!adapter.is_connected());
}

#[tokio::test]
async fn send_receive_returns_error_without_serial_feature() {
    let adapter = FtdiAdapter::new();
    let err = adapter
        .send_receive(&Bytes::from_static(&[0x10, 0x02]), Duration::from_secs(1))
        .await
        .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("requires 'serial' feature") || msg.contains("not connected"),
        "unexpected error: {err}"
    );
}

#[tokio::test]
async fn send_returns_error_without_serial_feature() {
    let adapter = FtdiAdapter::new();
    let err = adapter
        .send(&Bytes::from_static(&[0x3E, 0x80]))
        .await
        .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("requires 'serial' feature") || msg.contains("not connected"),
        "unexpected error: {err}"
    );
}
