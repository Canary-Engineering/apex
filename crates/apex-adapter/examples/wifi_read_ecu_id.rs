use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use apex_adapter::wifi::WifiAdapter;
use apex_transport::Transport;
use bytes::Bytes;

fn usage() -> ! {
    eprintln!(
        "Usage: wifi_read_ecu_id [adapter_ip] [port] [src_hex] [dst_hex]\n\
         \n\
         Defaults:\n\
         - adapter_ip: 192.168.4.1\n\
         - port: 6801\n\
         - src_hex: 0xF4\n\
         - dst_hex: (auto-scan)\n\
         \n\
         Examples:\n\
         cargo run -p apex-adapter --example wifi_read_ecu_id -- 192.168.4.1\n\
         cargo run -p apex-adapter --example wifi_read_ecu_id -- 192.168.4.1 6801 0xF4 0x10\n\
         \n\
         Env:\n\
         - APEX_WIFI_TIMEOUT_MS (default: 500)\n\
         - APEX_WIFI_SCAN_ALL=1 (scan dst 0x00..0xFF, slower)\n\
         "
    );
    std::process::exit(2);
}

fn parse_u8_hex(s: &str) -> Result<u8, String> {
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

fn asciiish(data: &[u8]) -> Option<String> {
    if data.is_empty() {
        return None;
    }
    // Trim at first NUL if present.
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    let s = &data[..end];
    if s.is_empty() {
        return None;
    }
    if s.iter()
        .all(|&b| (b as char).is_ascii_graphic() || b == b' ')
    {
        return Some(String::from_utf8_lossy(s).to_string());
    }
    None
}

fn format_bytes(data: &[u8]) -> String {
    if let Some(s) = asciiish(data) {
        return s;
    }
    format!("{:02X?}", data)
}

async fn try_read_did(adapter: &WifiAdapter, did: u16, timeout: Duration) -> Option<Vec<u8>> {
    let req = [0x22u8, (did >> 8) as u8, did as u8];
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
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 5 {
        usage();
    }

    let ip: IpAddr = if args.len() >= 2 {
        args[1].parse().unwrap_or_else(|_| usage())
    } else {
        IpAddr::V4(Ipv4Addr::new(192, 168, 4, 1))
    };

    let port: u16 = if args.len() >= 3 {
        args[2].parse().unwrap_or_else(|_| usage())
    } else {
        apex_adapter::wifi::WIFI_DEFAULT_PORT
    };

    let src: u8 = if args.len() >= 4 {
        parse_u8_hex(&args[3]).unwrap_or_else(|_| usage())
    } else {
        apex_adapter::wifi::DEFAULT_TESTER_ADDR
    };

    let timeout = std::env::var("APEX_WIFI_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(Duration::from_millis(500));

    let scan_all = std::env::var("APEX_WIFI_SCAN_ALL").ok().as_deref() == Some("1");

    let mut adapter = WifiAdapter::new_with(ip)
        .with_port(port)
        // dst will be overwritten per probe if scanning
        .with_logical_addrs(src, 0x00);
    adapter.connect().await?;

    // Prefer explicit dst if given. Otherwise, scan for a VIN responder.
    let dst_opt: Option<u8> = if args.len() >= 5 {
        Some(parse_u8_hex(&args[4]).unwrap_or_else(|_| usage()))
    } else {
        None
    };

    let dst = if let Some(dst) = dst_opt {
        dst
    } else {
        let mut candidates: Vec<u8> = vec![0x10, 0x12, 0x13, 0x18, 0x1B, 0x1F];
        if scan_all {
            candidates = (0u8..=0xFF).collect();
        }

        let mut found: Option<(u8, Vec<u8>)> = None;
        for cand in candidates {
            adapter.set_target_addr(cand);
            if let Some(vin) =
                try_read_did(&adapter, apex_common::ecu_type::dids::VIN, timeout).await
            {
                if vin.len() >= 17 && is_plausible_vin(&vin[..17]) {
                    found = Some((cand, vin[..17].to_vec()));
                    break;
                }
            }
        }

        let Some((dst, vin)) = found else {
            eprintln!(
                "No VIN responder found on {ip}:{port} with src=0x{src:02X}.\n\
                 Try:\n\
                 - Increase timeout: APEX_WIFI_TIMEOUT_MS=1500\n\
                 - Scan all dst: APEX_WIFI_SCAN_ALL=1\n\
                 - Verify the adapter exposes tcp/6801 (run wifi_probe)\n\
                 - Use an ENET cable if your adapter does not expose HSFZ"
            );
            std::process::exit(1);
        };

        println!(
            "Found VIN responder at dst=0x{dst:02X} vin={}",
            String::from_utf8_lossy(&vin)
        );
        dst
    };

    adapter.set_target_addr(dst);
    println!(
        "Reading IDs via WiFi/HSFZ: ip={ip} port={port} src=0x{src:02X} dst=0x{dst:02X} timeout_ms={}",
        timeout.as_millis()
    );

    // Common BMW/Bosch DID set. Not all will exist on all ECUs.
    let dids: &[(u16, &str)] = &[
        (0xF190, "VIN"),
        (0xF189, "SW_VERSION (F189)"),
        (0xF191, "HW_VERSION (F191)"),
        (0xF187, "SPARE_PART_NUMBER (F187)"),
        (0xF188, "ECU_SW_NUMBER (F188)"),
        (0xF180, "BOOT_SW_ID (F180)"),
        (0xF18A, "SYSTEM_SUPPLIER_ID (F18A)"),
    ];

    for (did, name) in dids {
        match try_read_did(&adapter, *did, timeout).await {
            Some(data) => println!("{name}: {}", format_bytes(&data)),
            None => println!("{name}: (no response / unsupported)"),
        }
    }

    println!("\nPaste these 3 things into Cursor:");
    println!(
        "hw_part_number = <use SPARE_PART_NUMBER (F187) if present; otherwise HW_VERSION (F191)>"
    );
    println!("sw_version = <SW_VERSION (F189)>");
    println!("Transport: WiFi adapter -> {ip}:{port} (HSFZ), src=0x{src:02X}, dst=0x{dst:02X}");

    Ok(())
}
