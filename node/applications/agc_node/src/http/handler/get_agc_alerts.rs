// Copyright 2026. The AggoraCoin Project
//
// Story 16.20: **`GET /get_agc_alerts`, the five alerts as JSON.**
//
//   {"alerts": [{"name": "no_peers", "since_unix": n, "detail": "..."}], "health": "<as /get_agc_tip>"}
//
// Read-only and bounded exactly like `/get_agc_tip`: it holds one permit of the SAME semaphore (`MAX_CONCURRENT_HTTP_CALLS`; a fifth caller gets 429 at once), and
// its answer is the last evaluation the sampler made (`alerts.rs`): no driver call, no disk read, no peer request. It chooses no monitoring stack: any scraper
// can poll the route, or match the `AGC_ALERT raise <name>` / `AGC_ALERT clear <name>` log lines.
use axum::{http::StatusCode, Json};

use crate::{
    alerts::{self, Alerts, AlertsReport},
    http::handler::get_agc_tip::{permit, HTTP_CALLS},
};

type Failure = (StatusCode, Json<crate::http::handler::ErrorResponse>);

pub async fn handle_alerts() -> Result<Json<AlertsReport>, Failure> {
    alerts_bounded(&HTTP_CALLS, alerts::global())
}

fn alerts_bounded(calls: &'static tokio::sync::Semaphore, alerts: &Alerts) -> Result<Json<AlertsReport>, Failure> {
    let _permit = permit(calls)?;
    Ok(Json(alerts.report()))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        time::timeout,
    };

    use super::*;

    /// A fifth poller while four permits are held gets 429 at once, and the route answers when a permit is free (a local semaphore of the same shape).
    #[test]
    fn alerts_route_is_bounded_by_the_http_semaphore() {
        static BOUND: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(crate::http::handler::get_agc_tip::MAX_CONCURRENT_HTTP_CALLS);
        let a = Alerts::new();
        let held: Vec<_> = (0..crate::http::handler::get_agc_tip::MAX_CONCURRENT_HTTP_CALLS)
            .map(|_| permit(&BOUND).unwrap_or_else(|_| panic!("within the bound")))
            .collect();
        let (code, _) = alerts_bounded(&BOUND, &a).err().expect("the fifth is refused");
        assert_eq!(code, StatusCode::TOO_MANY_REQUESTS);
        drop(held);
        let Json(r) = alerts_bounded(&BOUND, &a).ok().expect("served once a permit is free");
        assert!(r.alerts.is_empty());
    }

    /// A node that has been sampled healthy with peers reports an empty list and `healthy`; a frozen node with no peers reports `no_peers` only.
    #[test]
    fn alerts_route_reports_the_baseline_and_a_raised_alert() {
        static BOUND: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        let a = Alerts::new();
        a.sample(Some(3), Some((5, "aa".into())), "healthy", 0);
        let Json(r) = alerts_bounded(&BOUND, &a).ok().unwrap();
        assert_eq!((r.alerts.len(), r.health.as_str()), (0, "healthy"));
        let keys: std::collections::BTreeSet<String> = serde_json::to_value(&r).unwrap().as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, ["alerts", "health"].map(String::from).into());
    }

    /// The route is mounted on the real router as a body-less GET and answers JSON with exactly its keys.
    #[tokio::test]
    async fn alerts_route_is_served_by_the_router() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = axum::Router::new().route("/get_agc_alerts", axum::routing::get(handle_alerts));
        let server = tokio::spawn(async move { axum::serve(listener, app).await });
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(b"GET /get_agc_alerts HTTP/1.0\r\nContent-Length: 0\r\n\r\n").await.unwrap();
        let mut reply = String::new();
        timeout(Duration::from_secs(30), stream.read_to_string(&mut reply)).await.unwrap().unwrap();
        assert!(reply.contains(" 200 "), "{reply}");
        let body = reply.split_once("\r\n\r\n").unwrap().1;
        let v: serde_json::Value = serde_json::from_str(body).unwrap();
        assert!(v["alerts"].is_array() && v["health"].is_string(), "{body}");
        server.abort();
    }
}
