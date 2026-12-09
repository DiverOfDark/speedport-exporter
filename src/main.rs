//! Prometheus exporter for the Telekom Speedport 7.
//!
//! The router serves an unauthenticated, read-only JSON status API on port 80
//! (`/api/getRouterStatus`, `/api/getWanType`, ...), which is what its own web
//! UI shows before login. Every scrape of `/metrics` queries it once.

mod metrics;

use anyhow::Context;
use axum::{Router, extract::State, http::header, response::IntoResponse, routing::get};
use clap::Parser;
use metrics::{ENDPOINTS, Snapshot};
use serde_json::Value;
use std::{net::SocketAddr, sync::Arc, time::Duration, time::Instant};
use tracing::warn;

#[derive(Parser, Debug)]
#[command(version, about)]
struct Args {
    /// Base URL of the router.
    #[arg(long, env = "SPEEDPORT_URL", default_value = "http://speedport.ip")]
    url: String,

    /// Address to serve /metrics on.
    #[arg(long, env = "SPEEDPORT_LISTEN", default_value = "0.0.0.0:9877")]
    listen: SocketAddr,

    /// Timeout for each API request, in seconds.
    #[arg(long, env = "SPEEDPORT_TIMEOUT", default_value_t = 10)]
    timeout: u64,
}

struct App {
    client: reqwest::Client,
    base: String,
}

impl App {
    async fn fetch(&self, endpoint: &str) -> Option<Value> {
        let url = format!("{}/api/{endpoint}", self.base);
        let res = async {
            self.client
                .get(&url)
                .send()
                .await?
                .error_for_status()?
                .json::<Value>()
                .await
        }
        .await;
        match res {
            Ok(v) if v.is_object() => Some(v),
            Ok(_) => {
                warn!(%url, "answer is not a JSON object");
                None
            }
            Err(e) => {
                warn!(%url, error = %e, "request failed");
                None
            }
        }
    }

    async fn snapshot(&self) -> Snapshot {
        let start = Instant::now();
        let [router_status, wan, device, telephone] =
            futures::future::join_all(ENDPOINTS.map(|ep| self.fetch(ep)))
                .await
                .try_into()
                .expect("one result per endpoint");
        Snapshot {
            router_status,
            wan,
            device,
            telephone,
            duration_seconds: start.elapsed().as_secs_f64(),
        }
    }
}

async fn metrics_handler(State(app): State<Arc<App>>) -> impl IntoResponse {
    let body = metrics::render(&app.snapshot().await);
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let args = Args::parse();

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(args.timeout))
        .build()
        .context("building HTTP client")?;
    let app = Arc::new(App {
        client,
        base: args.url.trim_end_matches('/').to_string(),
    });

    let router = Router::new()
        .route("/metrics", get(metrics_handler))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(app);

    let listener = tokio::net::TcpListener::bind(args.listen)
        .await
        .with_context(|| format!("binding {}", args.listen))?;
    tracing::info!(listen = %args.listen, router = %args.url, "serving /metrics");
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .expect("SIGTERM handler");
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        })
        .await?;
    Ok(())
}
