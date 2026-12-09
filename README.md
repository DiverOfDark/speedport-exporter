# speedport-exporter

Prometheus exporter for the Telekom **Speedport 7** router.

The Speedport 7 serves a read-only JSON status API on port 80 that needs no login. Its own web UI uses the same API to show the status page before you sign in. The exporter queries it on every scrape. It needs no credentials and changes nothing on the router.

| Endpoint | Used for |
|---|---|
| `/api/getRouterStatus` | internet, broadband, WiFi, LAN and phone status; model |
| `/api/getWanType` | fibre (GPON) link, optical rx/tx power, supply voltage, signal fail/degrade events, line rate |
| `/api/getDeviceInfo` | uptime, vendor, firmware |
| `/api/getEUTelephoneInfo` | number of registered and reachable phone numbers |

Tested on a Speedport 7 Typ C (Askey `DT-HGW01A-ASK`, firmware 004.215.100) on Telekom FTTH. The API has no traffic counters, so there is no throughput metric.

Serial numbers, MAC addresses, public IPs, the SSID and phone numbers are never exported.

## Metrics

| Metric | Meaning |
|---|---|
| `speedport_up` | 1 if `getRouterStatus` answered |
| `speedport_scrape_success{endpoint}` | 1 per endpoint that answered with JSON |
| `speedport_scrape_duration_seconds` | time to query all endpoints |
| `speedport_info{model,device_name,vendor,firmware,partner,wan_type}` | always 1 |
| `speedport_internet_up` | internet connection up |
| `speedport_broadband_up` | DSL/fibre uplink up; 0 while internet is up = LTE fallback |
| `speedport_wifi_up`, `speedport_lan_up`, `speedport_phone_up` | 0/1 |
| `speedport_optical_link_up` | fibre optical link up |
| `speedport_gpon_registration_state{state}` | ONU state, O5 = operational |
| `speedport_optical_rx_power_dbm`, `speedport_optical_tx_power_dbm` | optical power |
| `speedport_optical_supply_voltage_volts` | optical module supply voltage |
| `speedport_gpon_signal_fail`, `speedport_gpon_signal_degrade` | event counts as reported by the router |
| `speedport_downstream_line_rate_bits`, `speedport_upstream_line_rate_bits` | line rate, bits/s |
| `speedport_uptime_seconds` | router uptime (minute resolution) |
| `speedport_phone_numbers_registered`, `speedport_phone_numbers_reachable` | telephony |

A value the router reports as `-` or `N/A` is left out rather than exported as 0.

## Run

```sh
speedport-exporter --url http://192.168.2.1
curl localhost:9877/metrics
```

| Flag | Env | Default |
|---|---|---|
| `--url` | `SPEEDPORT_URL` | `http://speedport.ip` |
| `--listen` | `SPEEDPORT_LISTEN` | `0.0.0.0:9877` |
| `--timeout` (seconds, per request) | `SPEEDPORT_TIMEOUT` | `10` |

`/healthz` answers `ok` without contacting the router.

## Helm chart

`charts/speedport-exporter` deploys the exporter together with:
- a ServiceMonitor
- a PrometheusRule with alerts: exporter unreachable, internet down, LTE fallback active, low optical receive power (warning at -27 dBm, critical at -28 dBm, the GPON class B+ limit), new signal-fail events
- optionally, a grafana-operator `GrafanaDashboard` (`grafanaDashboard.enabled`)

See `values.yaml`. Set `routerUrl` to the router's LAN address, because `speedport.ip` resolves only through the router's own DNS.

## Develop

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

The router's API is undocumented and can change with any firmware update.
