//! Server-sent events with `Response::stream`.
//!
//! `GET /events` sends one `tick` event a second, ten in all, each as soon as
//! it is produced. The reply owns the stream: a client that disconnects drops
//! it, and flatbed logs `stream ended` with `outcome=disconnected`.

use std::convert::Infallible;
use std::time::Duration;

use flatbed::bytes::Bytes;
use flatbed::{route, Flatbed, FlatbedConfig, FlatbedRouteError, Passthrough, Request, Response};
use futures::stream::{self, Stream};

const TICKS: u32 = 10;
const GAP: Duration = Duration::from_secs(1);

/// A stream of `tick` events; the request carries no body to decode.
#[route(
    "/events",
    method = "GET",
    tag = "Events",
    summary = "A tick a second",
    produces = "text/event-stream"
)]
async fn events(_req: Request<Passthrough>) -> Result<Response<()>, FlatbedRouteError> {
    Ok(Response::stream("text/event-stream", ticks()))
}

fn ticks() -> impl Stream<Item = Result<Bytes, Infallible>> {
    stream::unfold(1, |n| async move {
        if n > TICKS {
            return None;
        }
        if n > 1 {
            tokio::time::sleep(GAP).await;
        }
        let event = format!("id: {n}\nevent: tick\ndata: {{\"n\":{n}}}\n\n");
        Some((Ok(Bytes::from(event)), n + 1))
    })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt().init();
    let config = FlatbedConfig::new("sse")
        .host("0.0.0.0")
        .port(8080)
        .splash("sse — GET /events");
    Flatbed::run(config, |_| async { Ok(()) }).await?;
    Ok(())
}
