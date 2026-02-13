use std::net::IpAddr;
use std::time::Duration;

use apex_adapter::enet::EnetAdapter;
use apex_transport::Transport;
use bytes::Bytes;

fn parse_hex_u8(s: &str) -> Result<u8, String> {
    let s = s.trim();
    let s = s.strip_prefix("0x").unwrap_or(s);
    u8::from_str_radix(s, 16).map_err(|e| format!("invalid hex u8 '{s}': {e}"))
}

fn is_plausible_vin(vin: &[u8]) -> bool {
    if vin.len() != 17 {
        return false;
    }
    for &b in vin {
        let c = b as char;
        let is_digit = c.is_ascii_digit();
        let is_letter = c.is_ascii_uppercase();
        if !(is_digit || is_letter) {
            return false;
        }
        // VINs exclude I, O, Q.
        if matches!(c, 'I' | 'O' | 'Q') {
            return false;
        }
    }
    true
}

async fn try_read_did(
    adapter: &EnetAdapter,
    did: u16,
    timeout: Duration,
) -> Option<Vec<u8>> {
    let req = [
        0x22u8,
        (did >> 8) as u8,
        did as u8,
    ];
    let resp = adapter
        .send_receive(&Bytes::copy_from_slice(&req), timeout)
        .await
        .ok()?;
    if resp.len() < 3 {
        return None;
    }
    if resp[0] != 0x62 || resp[1] != (did >> 8) as u8 || resp[2] != did as u8 {
        return None;
    }
    Some(resp[3..].to_vec())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let addr_s = args.next().ok_or_else(|| {
        "Usage: enet_scan <ip> [port] [src_hex]\n\
         Example: cargo run -p apex-adapter --example enet_scan -- 169.254.1.1 6801 0xF4"
    })?;
    let addr: IpAddr = addr_s.parse()?;

    let port = args
        .next()
        .map(|s| s.parse::<u16>())
        .transpose()?
        .unwrap_or(apex_adapter::enet::ENET_DEFAULT_PORT);

    let src = match args.next() {
        Some(s) => parse_hex_u8(&s).map_err(|e| format!("{e}"))?,
        None => apex_adapter::enet::DEFAULT_TESTER_ADDR,
    };

    // Keep this fairly short to make full scans tolerable; increase if your setup is slow.
    let timeout = Duration::from_millis(
        std::env::var("APEX_ENET_TIMEOUT_MS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(250),
    );

    // 0x10 and 0x12 are common candidates across BMW tooling; if none respond, brute force 0x00..0xFF.
    let mut candidates: Vec<u8> = vec![0x10, 0x12, 0x13, 0x18, 0x1B, 0x1F];
    if std::env::var("APEX_ENET_SCAN_ALL").ok().as_deref() == Some("1") {
        candidates = (0u8..=0xFF).collect();
    }

    let mut adapter = EnetAdapter::new(addr)
        .with_port(port)
        // dst will be overwritten per probe
        .with_logical_addrs(src, 0x00);
    adapter.connect().await?;

    println!(
        "ENET scan: addr={addr} port={port} src=0x{src:02X} timeout_ms={}",
        timeout.as_millis()
    );
    println!("Probing {} destination addresses...", candidates.len());

    let mut any = false;
    for dst in candidates {
        adapter.set_target_addr(dst);

        // Primary probe: VIN
        let vin = match try_read_did(&adapter, apex_common::ecu_type::dids::VIN, timeout).await {
            Some(v) if v.len() >= 17 && is_plausible_vin(&v[..17]) => Some(v[..17].to_vec()),
            _ => None,
        };

        if vin.is_none() {
            continue;
        }
        any = true;

        let sw = try_read_did(&adapter, apex_common::ecu_type::dids::SW_VERSION, timeout).await;
        let supplier = try_read_did(&adapter, apex_common::ecu_type::dids::SYSTEM_SUPPLIER_ID, timeout).await;

        println!(
            "dst=0x{dst:02X} vin={} sw={} supplier={}",
            String::from_utf8_lossy(vin.as_ref().unwrap()),
            sw.as_deref()
                .map(|b| String::from_utf8_lossy(b).to_string())
                .unwrap_or_else(|| "?".into()),
            supplier
                .as_deref()
                .map(|b| format!("{:02X?}", b))
                .unwrap_or_else(|| "?".into())
        );
    }

    if !any {
        eprintln!(
            "No VIN responders found.\n\
             - If you're using an ENET cable, double-check the IP and that TCP {port} is reachable.\n\
             - Your vehicle may require DoIP (port 13400) instead of HSFZ/ENET.\n\
             - Or the HSFZ framing/addresses differ for your setup."
        );
    }

    Ok(())
}

