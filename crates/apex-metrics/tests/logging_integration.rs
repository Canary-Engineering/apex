use apex_metrics::channel::ChannelDefinition;
use apex_metrics::export::ExportFormat;
use apex_metrics::logging::{LoggingSession, LoggingState};
use apex_metrics::MonitorConfig;
use apex_test_utils::MockTransport;
use apex_uds::UdsClient;

fn make_config(channels: Vec<&str>) -> MonitorConfig {
    MonitorConfig {
        channels: channels.into_iter().map(|s| s.to_string()).collect(),
        poll_interval_ms: 100,
        log_to_file: false,
        export_format: ExportFormat::Csv,
    }
}

fn make_channel(id: &str, did: u16) -> ChannelDefinition {
    ChannelDefinition {
        id: id.into(),
        name: id.into(),
        unit: "unit".into(),
        did,
        offset: 0,
        length: 2,
        scale: 1.0,
        offset_value: 0.0,
        min_value: 0.0,
        max_value: 65535.0,
        decimal_places: 0,
    }
}

#[tokio::test]
async fn poll_once_requires_recording_state() {
    let mock = MockTransport::new();
    let uds = UdsClient::new(mock);
    let mut session = LoggingSession::new(uds, make_config(vec!["a"]), vec![make_channel("a", 0xF401)]);

    let err = session.poll_once().await.unwrap_err();
    assert!(
        err.to_string().contains("Cannot poll in state"),
        "unexpected error: {err}"
    );
}

#[test]
fn state_machine_start_pause_resume_stop() {
    let mock = MockTransport::new();
    let uds = UdsClient::new(mock);
    let mut session =
        LoggingSession::new(uds, make_config(vec!["a"]), vec![make_channel("a", 0xF401)]);

    assert_eq!(session.state(), LoggingState::Ready);

    session.start().unwrap();
    assert_eq!(session.state(), LoggingState::Recording);

    session.pause().unwrap();
    assert_eq!(session.state(), LoggingState::Paused);

    session.resume().unwrap();
    assert_eq!(session.state(), LoggingState::Recording);

    session.stop();
    assert_eq!(session.state(), LoggingState::Stopped);

    // Invalid transitions.
    assert!(session.pause().is_err());
    assert!(session.resume().is_err());
}

#[tokio::test]
async fn poll_once_reads_configured_channels_and_decodes() {
    let mock = MockTransport::new();

    // DID 0xF401 returns payload [0x00, 0x64] (100).
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0x64]);

    let uds = UdsClient::new(mock.clone());
    let config = make_config(vec!["a"]);
    let channels = vec![make_channel("a", 0xF401), make_channel("b", 0xF402)];
    let mut session = LoggingSession::new(uds, config, channels);

    session.start().unwrap();
    let batch = session.poll_once().await.unwrap();

    assert_eq!(batch.len(), 1);
    assert_eq!(session.sample_count(), 1);
    assert_eq!(batch[0].channel_id, "a");
    assert_eq!(batch[0].raw_value, vec![0x00, 0x64]);
    assert!((batch[0].decoded_value - 100.0).abs() < 1e-9);

    let reqs = mock.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].as_ref(), &[0x22, 0xF4, 0x01]);
}

#[tokio::test]
async fn poll_once_skips_channels_on_read_error() {
    let mock = MockTransport::new();

    // First channel ok, second channel returns NRC.
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0x01]);
    mock.push_nrc(0x22, 0x31);

    let uds = UdsClient::new(mock.clone());
    let config = make_config(vec!["a", "b"]);
    let channels = vec![make_channel("a", 0xF401), make_channel("b", 0xF402)];
    let mut session = LoggingSession::new(uds, config, channels);

    session.start().unwrap();
    let batch = session.poll_once().await.unwrap();

    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].channel_id, "a");
    assert_eq!(session.sample_count(), 1);

    let reqs = mock.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].as_ref(), &[0x22, 0xF4, 0x01]);
    assert_eq!(reqs[1].as_ref(), &[0x22, 0xF4, 0x02]);
}

#[tokio::test]
async fn export_csv_includes_samples() {
    let mock = MockTransport::new();
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0x64]);

    let uds = UdsClient::new(mock);
    let mut session = LoggingSession::new(
        uds,
        make_config(vec!["a"]),
        vec![make_channel("a", 0xF401)],
    );

    session.start().unwrap();
    session.poll_once().await.unwrap();

    let csv = session.export_csv();
    assert!(csv.starts_with("timestamp_ms,channel_id,decoded_value,unit\n"));
    assert!(csv.contains(",a,100.000,unit\n"));
}

