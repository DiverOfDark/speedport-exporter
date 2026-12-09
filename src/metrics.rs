//! Turns the Speedport 7 status API answers into Prometheus text format.
//!
//! The router reports almost everything as display strings ("Up",
//! "-26,78 dBm", "2488 Mbit/s", "0 d, 2H:34M"), so most of this module is
//! small parsers for those. A value that does not parse is left out rather
//! than reported as 0.

use serde_json::Value;
use std::fmt::Write;

/// The API endpoints the exporter reads, all under `<router>/api/`.
pub const ENDPOINTS: [&str; 4] = [
    "getRouterStatus",
    "getWanType",
    "getDeviceInfo",
    "getEUTelephoneInfo",
];

/// One scrape: the JSON body of each endpoint, or `None` if it failed.
#[derive(Debug, Default)]
pub struct Snapshot {
    pub router_status: Option<Value>,
    pub wan: Option<Value>,
    pub device: Option<Value>,
    pub telephone: Option<Value>,
    pub duration_seconds: f64,
}

impl Snapshot {
    fn by_endpoint(&self, endpoint: &str) -> Option<&Value> {
        match endpoint {
            "getRouterStatus" => self.router_status.as_ref(),
            "getWanType" => self.wan.as_ref(),
            "getDeviceInfo" => self.device.as_ref(),
            "getEUTelephoneInfo" => self.telephone.as_ref(),
            _ => None,
        }
    }
}

struct Writer {
    out: String,
}

impl Writer {
    fn family(&mut self, name: &str, kind: &str, help: &str) {
        let _ = writeln!(self.out, "# HELP {name} {help}");
        let _ = writeln!(self.out, "# TYPE {name} {kind}");
    }

    fn sample(&mut self, name: &str, labels: &[(&str, &str)], value: f64) {
        self.out.push_str(name);
        if !labels.is_empty() {
            self.out.push('{');
            for (i, (k, v)) in labels.iter().enumerate() {
                if i > 0 {
                    self.out.push(',');
                }
                let _ = write!(self.out, "{k}=\"{}\"", escape_label(v));
            }
            self.out.push('}');
        }
        let _ = writeln!(self.out, " {value}");
    }

    /// A gauge without labels; skipped entirely when the value is missing.
    fn gauge(&mut self, name: &str, help: &str, value: Option<f64>) {
        if let Some(v) = value {
            self.family(name, "gauge", help);
            self.sample(name, &[], v);
        }
    }
}

fn escape_label(v: &str) -> String {
    v.replace('\\', r"\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn field<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a str> {
    v?.get(key)?.as_str()
}

/// "Up", "true", "O5"-style states → 1/0. Returns None for "-" or "N/A".
pub fn parse_up(s: &str) -> Option<f64> {
    match s.trim().to_ascii_lowercase().as_str() {
        "up" | "true" | "connected" | "enabled" => Some(1.0),
        "down" | "false" | "disconnected" | "disabled" => Some(0.0),
        _ => None,
    }
}

/// Leading number of a display string, accepting a decimal comma:
/// "-26,78 dBm" → -26.78, "3275 mV" → 3275.
pub fn parse_number(s: &str) -> Option<f64> {
    let s = s.trim();
    let end = s
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == ',' || c == '.' || (i == 0 && c == '-')))
        .map_or(s.len(), |(i, _)| i);
    s[..end].replace(',', ".").parse().ok()
}

/// "3275 mV" → 3.275 (volts).
pub fn parse_volts(s: &str) -> Option<f64> {
    let n = parse_number(s)?;
    let unit = s
        .trim()
        .trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    match unit {
        "mV" => Some(n / 1000.0),
        "V" => Some(n),
        _ => None,
    }
}

/// "2488 Mbit/s" → 2.488e9 (bits per second).
pub fn parse_bitrate(s: &str) -> Option<f64> {
    let n = parse_number(s)?;
    let unit = s
        .trim()
        .trim_start_matches(|c: char| !c.is_ascii_alphabetic())
        .to_ascii_lowercase();
    let factor = match unit.as_str() {
        "bit/s" | "bps" => 1.0,
        "kbit/s" | "kbps" => 1e3,
        "mbit/s" | "mbps" => 1e6,
        "gbit/s" | "gbps" => 1e9,
        _ => return None,
    };
    Some(n * factor)
}

/// "0 d, 2H:34M" → 9240 (seconds). Every part is optional, but at least one
/// must be present.
pub fn parse_uptime(s: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut seen = false;
    let mut num = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        let factor = match c {
            'd' | 'D' => 86_400.0,
            'h' | 'H' => 3_600.0,
            'm' | 'M' => 60.0,
            's' | 'S' => 1.0,
            _ => {
                if !num.is_empty() && !c.is_whitespace() {
                    num.clear();
                }
                continue;
            }
        };
        if num.is_empty() {
            continue;
        }
        total += num.parse::<f64>().ok()? * factor;
        seen = true;
        num.clear();
    }
    seen.then_some(total)
}

/// Prometheus text format for one scrape.
pub fn render(snap: &Snapshot) -> String {
    let mut w = Writer { out: String::new() };
    let rs = snap.router_status.as_ref();
    let wan = snap.wan.as_ref();
    let dev = snap.device.as_ref();
    let tel = snap.telephone.as_ref();

    w.gauge(
        "speedport_up",
        "1 if the router answered getRouterStatus.",
        Some(if rs.is_some() { 1.0 } else { 0.0 }),
    );
    w.family(
        "speedport_scrape_success",
        "gauge",
        "1 if the API endpoint answered with JSON.",
    );
    for ep in ENDPOINTS {
        let ok = snap.by_endpoint(ep).is_some();
        w.sample(
            "speedport_scrape_success",
            &[("endpoint", ep)],
            if ok { 1.0 } else { 0.0 },
        );
    }
    w.gauge(
        "speedport_scrape_duration_seconds",
        "Time taken to query all API endpoints.",
        Some(snap.duration_seconds),
    );

    if let Some(rs) = rs {
        let model = field(Some(rs), "model_name").unwrap_or("");
        let name = field(Some(rs), "device_name").unwrap_or("");
        let partner = field(Some(rs), "partner_id").unwrap_or("");
        let vendor = field(dev, "vendor").unwrap_or("");
        let firmware = field(dev, "firmware_version")
            .or_else(|| field(dev, "swVersion"))
            .unwrap_or("");
        let wan_type = field(wan, "type").unwrap_or("");
        w.family(
            "speedport_info",
            "gauge",
            "Router model and firmware; always 1.",
        );
        w.sample(
            "speedport_info",
            &[
                ("model", model),
                ("device_name", name),
                ("vendor", vendor),
                ("firmware", firmware),
                ("partner", partner),
                ("wan_type", wan_type),
            ],
            1.0,
        );
    }

    let status = [
        (
            "speedport_internet_up",
            "1 if the router reports the internet connection up.",
            "internetStatus",
        ),
        (
            "speedport_broadband_up",
            "1 if the DSL or fibre uplink is up. 0 while internet is up means the LTE fallback is in use.",
            "broadbandStatus",
        ),
        (
            "speedport_wifi_up",
            "1 if WiFi is switched on.",
            "wifiStatus",
        ),
        (
            "speedport_lan_up",
            "1 if the LAN ports are up.",
            "lanStatus",
        ),
        ("speedport_phone_up", "1 if telephony is up.", "phoneStatus"),
    ];
    for (name, help, key) in status {
        w.gauge(name, help, field(rs, key).and_then(parse_up));
    }

    w.gauge(
        "speedport_optical_link_up",
        "1 if the fibre (GPON) optical link is up.",
        field(wan, "optical_link_status").and_then(parse_up),
    );
    if let Some(state) = field(wan, "registration_state").filter(|s| !s.is_empty()) {
        w.family(
            "speedport_gpon_registration_state",
            "gauge",
            "GPON ONU registration state (O1..O7); always 1. O5 is operational.",
        );
        w.sample(
            "speedport_gpon_registration_state",
            &[("state", state)],
            1.0,
        );
    }
    w.gauge(
        "speedport_optical_rx_power_dbm",
        "Received optical power in dBm. GPON class B+ needs at least -28 dBm.",
        field(wan, "rx_signal_level").and_then(parse_number),
    );
    w.gauge(
        "speedport_optical_tx_power_dbm",
        "Transmitted optical power in dBm.",
        field(wan, "tx_signal_level").and_then(parse_number),
    );
    w.gauge(
        "speedport_optical_supply_voltage_volts",
        "Optical module supply voltage.",
        field(wan, "voltage_level").and_then(parse_volts),
    );
    w.gauge(
        "speedport_gpon_signal_fail",
        "GPON signal-fail (SF) event count as reported by the router.",
        field(wan, "signal_fail").and_then(parse_number),
    );
    w.gauge(
        "speedport_gpon_signal_degrade",
        "GPON signal-degrade (SD) event count as reported by the router.",
        field(wan, "signal_degrade").and_then(parse_number),
    );
    w.gauge(
        "speedport_downstream_line_rate_bits",
        "Downstream line rate in bits per second.",
        field(wan, "internet_status_downstream").and_then(parse_bitrate),
    );
    w.gauge(
        "speedport_upstream_line_rate_bits",
        "Upstream line rate in bits per second.",
        field(wan, "internet_status_upstream").and_then(parse_bitrate),
    );

    w.gauge(
        "speedport_uptime_seconds",
        "Router uptime (minute resolution).",
        field(dev, "uptime").and_then(parse_uptime),
    );

    if let Some(tel) = tel {
        let registered = tel
            .get("registered_phone_numbers")
            .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(parse_number)));
        w.gauge(
            "speedport_phone_numbers_registered",
            "Phone numbers configured on the router.",
            registered,
        );
        // Comma-separated with a leading empty entry: ",In_reach,In_reach".
        if let Some(reach) = field(Some(tel), "phone_numbers_reach") {
            let n = reach
                .split(',')
                .filter(|s| s.trim().eq_ignore_ascii_case("in_reach"))
                .count();
            w.gauge(
                "speedport_phone_numbers_reachable",
                "Phone numbers currently registered with the provider.",
                Some(n as f64),
            );
        }
    }

    w.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers() {
        assert_eq!(parse_number("-26,78 dBm"), Some(-26.78));
        assert_eq!(parse_number("2,53 dBm"), Some(2.53));
        assert_eq!(parse_number("5"), Some(5.0));
        assert_eq!(parse_number("-"), None);
        assert_eq!(parse_number("N/A"), None);
        assert_eq!(parse_volts("3275 mV"), Some(3.275));
        assert_eq!(parse_bitrate("2488 Mbit/s"), Some(2.488e9));
        assert_eq!(parse_bitrate("1244 Mbit/s"), Some(1.244e9));
        assert_eq!(parse_bitrate("N/A"), None);
    }

    #[test]
    fn up() {
        assert_eq!(parse_up("Up"), Some(1.0));
        assert_eq!(parse_up("true"), Some(1.0));
        assert_eq!(parse_up("Down"), Some(0.0));
        assert_eq!(parse_up("-"), None);
    }

    #[test]
    fn uptime() {
        assert_eq!(parse_uptime("0 d, 2H:34M"), Some(9240.0));
        assert_eq!(parse_uptime("12 d, 0H:05M"), Some(12.0 * 86400.0 + 300.0));
        assert_eq!(parse_uptime("-"), None);
    }

    fn fixture() -> Snapshot {
        // Shape from a Speedport 7 Typ C (firmware 004.215.100); identifiers
        // replaced with placeholders.
        Snapshot {
            router_status: Some(json!({
                "wifiStatus": "true", "internetStatus": "Up", "wifi_ssid": "example",
                "ipAdd": "192.0.2.1", "broadbandStatus": "Up", "partner_id": "telekom-de",
                "lanStatus": "true", "phoneStatus": "Up", "hostname": "speedport.ip",
                "ipv6_address": "2001:db8::1", "device_name": "Speedport 7 Typ C",
                "model_name": "DT-HGW01A-ASK"
            })),
            wan: Some(json!({
                "DSL_link_status": "Disabled", "GPON_link_status": "O5",
                "optical_link_status": "Up", "registration_state": "O5",
                "gpon_serial_number": "ASKY00000000", "type": "GPON",
                "rx_signal_level": "-26,78 dBm", "tx_signal_level": "2,53 dBm",
                "voltage_level": "3275 mV", "signal_fail": "5", "signal_degrade": "9",
                "frames_lost": "-", "crcErrors": "N/A",
                "internet_status_downstream": "2488 Mbit/s",
                "internet_status_upstream": "1244 Mbit/s"
            })),
            device: Some(json!({
                "serialNum": "000000000000", "vendor": "Askey", "uptime": "0 d, 2H:34M",
                "macAdd": "00:00:5E:00:53:00", "firmware_version": "004.215.100"
            })),
            telephone: Some(json!({
                "registered_phone_numbers": 3,
                "phone_numbers": ",*000,*000,*000",
                "phone_numbers_reach": ",In_reach,In_reach,Not_reach"
            })),
            duration_seconds: 0.05,
        }
    }

    #[test]
    fn renders_fixture() {
        let out = render(&fixture());
        for line in [
            "speedport_up 1",
            "speedport_scrape_success{endpoint=\"getWanType\"} 1",
            "speedport_internet_up 1",
            "speedport_broadband_up 1",
            "speedport_optical_link_up 1",
            "speedport_gpon_registration_state{state=\"O5\"} 1",
            "speedport_optical_rx_power_dbm -26.78",
            "speedport_optical_tx_power_dbm 2.53",
            "speedport_optical_supply_voltage_volts 3.275",
            "speedport_gpon_signal_fail 5",
            "speedport_downstream_line_rate_bits 2488000000",
            "speedport_uptime_seconds 9240",
            "speedport_phone_numbers_registered 3",
            "speedport_phone_numbers_reachable 2",
        ] {
            assert!(out.lines().any(|l| l == line), "missing {line:?} in\n{out}");
        }
        assert!(out.contains("model=\"DT-HGW01A-ASK\""));
        assert!(out.contains("firmware=\"004.215.100\""));
        // Identifiers never reach the metrics.
        for secret in [
            "192.0.2.1",
            "2001:db8",
            "ASKY",
            "00:00:5E",
            "*000",
            "example",
        ] {
            assert!(!out.contains(secret), "{secret} leaked");
        }
    }

    #[test]
    fn router_down() {
        let out = render(&Snapshot::default());
        assert!(out.contains("speedport_up 0"));
        assert!(out.contains("speedport_scrape_success{endpoint=\"getRouterStatus\"} 0"));
        assert!(!out.contains("speedport_internet_up"));
        assert!(!out.contains("speedport_info"));
    }

    #[test]
    fn label_escaping() {
        assert_eq!(escape_label("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }
}
