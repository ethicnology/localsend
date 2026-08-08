#![cfg(feature = "http")]

//! The request bodies the server buffers whole must be bounded.
//!
//! `register`, `prepare-upload`, the v3 endpoints and the internal `show` route
//! read their body into memory before parsing it. Every one of them is
//! reachable by anyone on the network — any valid certificate is accepted, and
//! the web pages make client certificates optional altogether — so an
//! unbounded body is a remote memory exhaustion.

use localsend::http::server::v2::ServerEventV2;
use localsend::http::server::{start_with_port, ServerConfigV2};
use localsend::http::state::ClientInfo;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

/// Resident set size of this process, in bytes.
#[cfg(target_os = "linux")]
fn rss_bytes() -> u64 {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap();
    let pages: u64 = statm.split_whitespace().nth(1).unwrap().parse().unwrap();
    pages * 4096
}

/// Sends far more than any legitimate register payload and expects the server
/// to cut the request off instead of buffering all of it.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn oversized_register_body_is_rejected() {
    /// Size of each chunk of the body.
    const CHUNK: usize = 1024 * 1024;

    /// How much is offered in total. Far above the register body limit.
    const TOTAL_MIB: usize = 512;

    /// How much growth of the resident set is tolerated. Well above the
    /// limit itself, so that unrelated allocations do not fail the test.
    const MAX_GROWTH_MIB: u64 = 64;

    let port = 40999;
    let (event_tx, _event_rx) = mpsc::channel::<ServerEventV2>(16);
    let (stop_tx, stop_rx) = oneshot::channel::<()>();

    start_with_port(
        port,
        None, // plain HTTP
        ClientInfo {
            alias: "Test Server".to_string(),
            version: "2.2".to_string(),
            device_model: None,
            device_type: None,
            token: "server-fingerprint".to_string(),
        },
        None,
        Some(ServerConfigV2 {
            pin: None,
            verify_checksums: true,
            event_tx,
        }),
        None,
        stop_rx,
    )
    .await
    .expect("Failed to start server");

    for _ in 0..100 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let before = rss_bytes();

    // Chunked transfer encoding, so no Content-Length announces the size
    // up front and the limit has to be enforced while reading.
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    stream
        .write_all(
            b"POST /api/localsend/v2/register HTTP/1.1\r\n\
              Host: 127.0.0.1\r\n\
              Content-Type: application/json\r\n\
              Transfer-Encoding: chunked\r\n\r\n",
        )
        .await
        .unwrap();

    let chunk_header = format!("{CHUNK:x}\r\n");
    let payload = vec![b'A'; CHUNK];
    let mut refused = false;
    for _ in 0..TOTAL_MIB {
        if stream.write_all(chunk_header.as_bytes()).await.is_err()
            || stream.write_all(&payload).await.is_err()
            || stream.write_all(b"\r\n").await.is_err()
        {
            refused = true;
            break;
        }
    }

    let growth_mib = rss_bytes().saturating_sub(before) / 1024 / 1024;

    // The response may already be gone with the connection; read it if present.
    let mut response = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut response)).await;
    let response = String::from_utf8_lossy(&response);

    drop(stop_tx);

    assert!(
        refused || response.contains("413"),
        "the server accepted a {TOTAL_MIB} MiB register body"
    );
    assert!(
        growth_mib < MAX_GROWTH_MIB,
        "the server buffered the body: resident set grew by {growth_mib} MiB"
    );
}
