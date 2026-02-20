use apex_metrics::channel::{AlertThresholds, ChannelDefinition, ChannelReadMethod};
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
        auto_start_pedal_threshold: None,
        auto_start_channel_id: None,
        shift_light_rpm: None,
        peak_hold_ms: None,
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
        category: apex_metrics::channel::ChannelCategory::Performance,
        read_method: apex_metrics::channel::ChannelReadMethod::Did,
        alert: None,
    }
}

#[tokio::test]
async fn poll_once_requires_recording_state() {
    let mock = MockTransport::new();
    let uds = UdsClient::new(mock);
    let mut session =
        LoggingSession::new(uds, make_config(vec!["a"]), vec![make_channel("a", 0xF401)]);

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

fn make_channel_with_alert(id: &str, did: u16, min: f64, max: f64) -> ChannelDefinition {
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
        category: apex_metrics::channel::ChannelCategory::Performance,
        read_method: ChannelReadMethod::Did,
        alert: Some(AlertThresholds { min, max }),
    }
}

#[tokio::test]
async fn export_csv_includes_samples() {
    let mock = MockTransport::new();
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0x64]);

    let uds = UdsClient::new(mock);
    let mut session =
        LoggingSession::new(uds, make_config(vec!["a"]), vec![make_channel("a", 0xF401)]);

    session.start().unwrap();
    session.poll_once().await.unwrap();

    let csv = session.export_csv();
    assert!(csv.starts_with("timestamp_ms,channel_id,decoded_value,unit\n"));
    assert!(csv.contains(",a,100.000,unit\n"));
}

#[tokio::test]
async fn peak_values_tracked_across_polls() {
    let mock = MockTransport::new();
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0x64]); // 100
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0x32]); // 50
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0xC8]); // 200

    let uds = UdsClient::new(mock);
    let mut session =
        LoggingSession::new(uds, make_config(vec!["a"]), vec![make_channel("a", 0xF401)]);

    session.start().unwrap();
    session.poll_once().await.unwrap();
    session.poll_once().await.unwrap();
    session.poll_once().await.unwrap();

    let peaks = session.peak_values();
    let (min, max) = peaks.get("a").expect("peak for channel a");
    assert!((*min - 50.0).abs() < 1e-9, "min should be 50, got {min}");
    assert!((*max - 200.0).abs() < 1e-9, "max should be 200, got {max}");
}

#[tokio::test]
async fn check_alerts_fires_on_exceed() {
    let mock = MockTransport::new();
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x01, 0xF4]); // 500

    let channels = vec![make_channel_with_alert("a", 0xF401, 10.0, 400.0)];
    let uds = UdsClient::new(mock);
    let mut session = LoggingSession::new(uds, make_config(vec!["a"]), channels);

    session.start().unwrap();
    let batch = session.poll_once().await.unwrap();

    let alerts = session.check_alerts(&batch);
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].channel_id, "a");
    assert!(alerts[0].is_over_max);
    assert!((alerts[0].threshold - 400.0).abs() < 1e-9);
}

#[tokio::test]
async fn check_alerts_fires_on_under_min() {
    let mock = MockTransport::new();
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0x05]); // 5

    let channels = vec![make_channel_with_alert("a", 0xF401, 10.0, 400.0)];
    let uds = UdsClient::new(mock);
    let mut session = LoggingSession::new(uds, make_config(vec!["a"]), channels);

    session.start().unwrap();
    let batch = session.poll_once().await.unwrap();

    let alerts = session.check_alerts(&batch);
    assert_eq!(alerts.len(), 1);
    assert!(!alerts[0].is_over_max);
    assert!((alerts[0].threshold - 10.0).abs() < 1e-9);
}

#[tokio::test]
async fn check_alerts_empty_when_in_range() {
    let mock = MockTransport::new();
    mock.push_ok(&[0x62, 0xF4, 0x01, 0x00, 0x64]); // 100

    let channels = vec![make_channel_with_alert("a", 0xF401, 10.0, 400.0)];
    let uds = UdsClient::new(mock);
    let mut session = LoggingSession::new(uds, make_config(vec!["a"]), channels);

    session.start().unwrap();
    let batch = session.poll_once().await.unwrap();

    let alerts = session.check_alerts(&batch);
    assert!(alerts.is_empty());
}
