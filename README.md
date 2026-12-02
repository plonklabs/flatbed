# flatbed

A small Rust HTTP framework for services that speak
[FlatBuffers](https://flatbuffers.dev/). You define your messages once in a
`.fbs` schema, flatbed generates the Rust types, and you write handlers that
take a typed request and return a typed response:

```rust
#[route("/ping")]
async fn handle_ping(req: Request<PingRequest>) -> Result<Response<PingResponse>, FlatbedError> {
    Ok(Response::ok(PingResponse { message: format!("pong: {}", req.body.message) }))
}
```

Built on [Hyper](https://hyper.rs/), routes are registered at compile time
(no router setup code, no reflection at runtime), the same handler serves both
JSON and binary FlatBuffer clients, and — if you opt in — an OpenAPI spec is
generated for you from the routes you declared.

[![crates.io](https://img.shields.io/crates/v/flatbed.svg)](https://crates.io/crates/flatbed)
[![docs.rs](https://img.shields.io/docsrs/flatbed)](https://docs.rs/flatbed)
[![CI](https://github.com/plonklabs/flatbed/actions/workflows/ci.yml/badge.svg)](https://github.com/plonklabs/flatbed/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

## What flatbed is (and isn't)

flatbed is meant for **internal services that sit behind a proxy** — a reverse
proxy, API gateway, or service-mesh sidecar (Envoy, nginx, Linkerd, …). That
proxy is expected to terminate TLS and handle mTLS, certificates, and external
routing. So flatbed itself ships **no TLS at all** — no `rustls`, no
`native-tls` — and serves plain HTTP/1.1 or HTTP/2 cleartext (h2c), both
auto-negotiated. The result is a deliberately small framework: it does typed
request/response handling and route dispatch, and leaves transport security to
the layer that's already doing it.

If you need a server that terminates TLS itself and faces the public internet
directly, flatbed is not the right tool. If you're writing a service that runs
behind a gateway (very common in Kubernetes and service-mesh setups), it's a
good fit.

## Install

```bash
cargo add flatbed
```

For FlatBuffer codegen from `.fbs` schemas, also add `flatbed_build` to your
build dependencies.

### `flatbed` CLI

`flatbed` is a standalone FlatBuffer codegen tool. It takes a directory of
`.fbs` schemas and emits the Rust bindings flatbed services compile against —
`<stem>_generated.rs` (the FlatBuffer types) and `<stem>_flatbed.rs` (the
flatbed request/response glue) — plus the `.bfbs` reflection blobs.

Normally that codegen runs inside a `build.rs` via `flatbed_build::Config`. The
CLI does the same work **without compiling the workspace**, so you can
regenerate bindings by hand or run codegen as its own CI step (e.g. to check the
committed `_generated.rs` is still in sync with the schemas).

```bash
flatbed generate --schemas-dir ./schemas --out ./src/generated
```

It walks the top-level `.fbs` files in `--schemas-dir` (subdirectories like
`v1/` are pulled in via FlatBuffer `include` directives, not compiled as roots)
and writes the output into `--out`. The pinned `flatc` from `.flatc-version`
must be on `PATH`. `flatbed --version` reports the installed crate version.

Install it either way:

```bash
# From crates.io, built locally (any platform):
cargo install flatbed_build

# Or a prebuilt binary from the GitHub release. Detect your OS + arch:
OS=$(uname -s | tr '[:upper:]' '[:lower:]')
ARCH=$(uname -m); case "$ARCH" in x86_64) ARCH=amd64 ;; aarch64|arm64) ARCH=arm64 ;; esac
curl -fsSL -o flatbed \
  "https://github.com/plonklabs/flatbed/releases/latest/download/flatbed-${OS}-${ARCH}"
chmod +x flatbed
```

Prebuilt binaries are published as
[GitHub release assets](https://github.com/plonklabs/flatbed/releases/latest),
not as GitHub Packages, each with a `.sha256` checksum file. Linux and macOS
(`amd64` + `arm64` each) are prebuilt; on any other platform use
`cargo install flatbed_build`.

## Quick example

```rust
use flatbed::{route, Flatbed, FlatbedConfig, FlatbedError, Request, Response};

#[route("/ping")]
async fn handle_ping(req: Request<PingRequest>) -> Result<Response<PingResponse>, FlatbedError> {
    Ok(Response::ok(PingResponse {
        message: format!("pong: {}", req.body.message),
    }))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let config = FlatbedConfig::new("ping").host("0.0.0.0").port(8080);
    Flatbed::run(config, |_| async { Ok(()) }).await
}
```

See [`crates/flatbed/README.md`](crates/flatbed/README.md) for the full API
walkthrough — route registration, request/response types, error handling,
telemetry, OpenAPI generation, and the boot lifecycle.

## How a request flows

**1. Schemas define your types.** You describe each message in a FlatBuffer
schema (`.fbs`), and codegen turns it into a Rust type:

```fbs
// schemas/ping.fbs
table PingRequest  { message: string; }
table PingResponse { message: string; }
```

Codegen normally runs in a `build.rs` (via `flatbed_build::Config`), or you can
run it by hand with the [`flatbed` CLI](#flatbed-cli). Either way you get the
Rust `PingRequest` / `PingResponse` types your handler names in
`Request<PingRequest>` and `Response<PingResponse>`.

**2. One handler, two wire formats.** flatbed decodes the body by the request's
`Content-Type` and encodes the response by its `Accept` when that names a codec,
else by the same `Content-Type`:

| Request `Content-Type`         | Body is parsed as | Response is encoded as |
| ------------------------------ | ----------------- | ---------------------- |
| `application/json`             | JSON              | JSON                   |
| `application/x-flatbuffers`    | binary FlatBuffer | binary FlatBuffer      |

The **response mirrors the request format unless `Accept` says otherwise**, so
the same handler serves a browser sending JSON and a service sending packed
FlatBuffer bytes — you write it once — and a bodiless `GET` can still ask for
JSON with `Accept: application/json`. An `Accept` naming neither codec (a
browser's `*/*`, say) changes nothing. A body-bearing request (POST/PUT/…) with
neither content type is rejected with `415 Unsupported Media Type`.

This is why FlatBuffers are a good fit here: the binary format is compact and
zero-copy for service-to-service traffic, while the JSON view keeps the same
endpoints easy to hit with `curl` or from a browser during development.

## OpenAPI (optional)

Enable the `openapi` feature and flatbed generates an
[OpenAPI 3](https://www.openapis.org/) document from the routes you've already
declared — no separate spec to hand-maintain. The `#[route]` macro captures each
request/response type's fields at compile time, and the server exposes:

- `GET /openapi.json` — the spec for the latest API version
- `GET /v{version}/openapi.json` — a specific version (routes can be tagged with
  a version; it defaults to `v1`)

Point Swagger UI, Redoc, or a client generator at those endpoints and they stay
in sync with the code automatically.

## TypeScript client

A service's OpenAPI spec (`/openapi.json`) and served FlatBuffer schema
(`/schema.bfbs`) are enough to generate a fully typed TypeScript client — no Rust
toolchain, no `flatc`. [`@plonklabs/flatbed-client`](clients/ts/flatbed-client)
reads both and emits typed methods, one per route:

```bash
npm i -D @plonklabs/flatbed-client
npx flatbed-client generate --server http://localhost:8080 --out src/api
```

```ts
import { createFlatbedClient } from "./api";

const api = createFlatbedClient({ baseUrl: "http://localhost:8080" });

const pong = await api.postPing({ body: { message: "hi" } });                     // FlatBuffer (default)
const pongJson = await api.postPing({ body: { message: "hi" } }, { as: "json" }); // JSON, per call
```

The generated client speaks the same two wire formats the server does. See the
[package README](clients/ts/flatbed-client) for the full walkthrough and
[`clients/ts/examples/openapi-consumer`](clients/ts/examples/openapi-consumer) for
a runnable end-to-end example. The [`production`](examples/production) example is
a deploy-shaped server — a business route plus telemetry and served reflection —
to point the generator at.

## Serving static files and a bundled SPA

A flatbed service can serve a built frontend (a Vite/React `dist/`, say)
alongside its JSON API from the **same origin** — one box, no CORS. Mount a
directory with `static_route!`:

```rust
// Declared #[route]s win; every other GET is served from dist/.
// Unknown non-API paths fall back to index.html for client-side routing.
flatbed::static_route!(mount = "/", dir = "/app/dist", fallback = "index.html");
```

Files are read from the container filesystem at request time, so ship the
directory in your image (e.g. `COPY dist/ /app/dist`). A binary that has to
carry its page itself — an installed CLI, say — embeds the directory instead,
with `embed` in place of `dir`; the path is relative to the crate's manifest
and the files are compiled in and served from memory:

```rust
flatbed::static_route!(mount = "/", embed = "web/dist", fallback = "index.html");
```

Either way the `Content-Type` comes
from the file extension; `Cache-Control` is `no-cache` for HTML and other
stable-name files (`json`, `txt`, `ico`, `xml`, `webmanifest`), and
`public, max-age=31536000, immutable` for content-hashed assets. A missing path
*with* an extension is a real `404` (a broken asset URL isn't masked by the
shell); an extensionless miss serves the `fallback`. Declared routes always take
precedence, so `/api/*` keeps working under a `/` mount, and
`no_fallback = ["/api/"]` makes a miss under that mount-relative prefix a
`404` rather than the shell, so a mistyped API path is not answered with HTML. (A configured
`splash` banner answers `GET /` ahead of a root mount — don't set both.)

For a handler that needs to return a body the JSON/FlatBuffer path can't express
— HTML, CSV, an image — `Response::raw` sets the bytes and `Content-Type`
directly:

```rust
#[route("/report.csv", method = "POST")]
async fn report(req: Request<ReportQuery>) -> Result<Response<()>, FlatbedRouteError> {
    Ok(Response::raw(build_csv(&req.body).into_bytes(), "text/csv; charset=utf-8"))
}
```

The [`raw-response`](examples/raw-response) example returns CSV and SVG from
handlers; the [`static-assets`](examples/static-assets) example serves a bundled
`dist/` alongside a JSON API.

## Streamed replies

`Response::stream(content_type, stream)` sends a reply chunk by chunk as a
`Stream<Item = Result<Bytes, E>>` yields it, instead of buffering a whole body
— server-sent events, or a provider's reply forwarded as it arrives:

```rust
#[route("/v1/responses", method = "POST", max_body = 25 * 1024 * 1024,
        produces = "text/event-stream, application/json")]
async fn responses(req: Request<Passthrough>) -> Result<Response<()>, FlatbedRouteError> {
    let upstream = forward(req.body.0).await?; // e.g. a reqwest::Response
    Ok(Response::stream("text/event-stream", upstream.bytes_stream()))
}
```

- **Disconnects cancel the stream.** The response owns the stream. When the
  client goes away, hyper drops the body and the stream with it, so whatever
  the stream holds (an upstream connection, say) is closed then. There is no
  cancellation token to check.
- **A mid-stream error aborts the transfer.** The status and headers are
  already sent, so an `Err` from the stream cannot become an error response:
  the HTTP/1.1 connection closes without the final chunk and an HTTP/2 stream
  is reset, so the client sees a truncated body, not a complete one. The
  failure reaches the `ErrorReporter` as a `RouteFailure` with code
  `STREAM_ERROR` and the status that was sent.
- Every streamed reply logs `stream ended` once, with its request id, byte
  count, duration and `outcome`: `completed`, `disconnected` or `failed`.
- A HEAD on a streaming route answers without polling the stream and without
  `content-length`. A `#[nats_route]` cannot stream: it answers `500`
  `STREAM_NOT_SUPPORTED`.

### Request bodies

Buffered request bodies are limited to **16 MiB** by default
(`FlatbedConfig::max_request_body(bytes)`); a route raises or lowers its own
limit with `#[route(.., max_body = ..)]`, any constant expression. A body past
the limit is answered `413` `PAYLOAD_TOO_LARGE` — before it is read when
`content-length` declares it, as soon as a chunked body grows past it. An
early `413` leaves the body unread and the HTTP/1.1 connection is closed, so a
client still sending sees a reset; a client that sends
`Expect: 100-continue` reads the `413` before sending a byte.

`Request<Passthrough>` hands the route the body as sent, as
`Passthrough(pub Bytes)`, undecoded and not copied — for a route that forwards
it byte for byte. The content type still has to be JSON or FlatBuffers (`415`
otherwise). `#[nats_route]` does not accept it.

### `produces`

A raw or streamed reply has no schema, so `/openapi.json` cannot infer its
media type. `#[route(.., produces = "text/event-stream, application/json")]`
lists the route's `200` media types, each with an opaque schema. The
[TypeScript client](#typescript-client) skips (and names) any operation that
produces something other than JSON or FlatBuffers.

### Shutdown and deployment

On `SIGTERM` the listener closes, so new connections are refused, and
readiness drops in-process. Each open connection takes no new requests and
finishes the ones it has: in-flight replies, streamed or buffered, are held
for up to `FlatbedConfig::shutdown_timeout` (30 s by default), and whatever is
still open past it is cut. With an `ErrorReporter` flush of up to 2 s on each
side of the hold, the process exits at most **`shutdown_timeout` + 4 s** after
the signal.

The pod has to give it that long, and keep traffic flowing meanwhile:

- `terminationGracePeriodSeconds` ≥ preStop sleep + `shutdown_timeout` + 4 s,
  plus a margin.
- The proxy sidecar must outlive the app — a native sidecar (an init
  container with `restartPolicy: Always`) stops only after the app container
  exits. A sidecar that stops first cuts the streams flatbed is holding.
- A preStop sleep covers endpoint propagation: the pod leaves the
  EndpointSlice on deletion, but proxies keep routing to it until they hear,
  so the app should not stop listening before then.

On a platform that fixes these values, set neither in the service. PlonkBox
fixes them at a 20 s preStop, a 60 s grace period and a native Envoy sidecar,
so the default budget fits (20 + 30 + 4 = 54 ≤ 60), as does any
`shutdown_timeout` up to about 36 s.

The [`sse`](examples/sse) example serves a server-sent-events stream.

## Paginated lists (optional)

With the `pagination` feature, flatbed owns the page shape, the cursor, and
page-size policy; the service owns its filters, its order, and its storage.
Mark a request/response pair `(paginated)` in the schema (declare
`attribute "paginated";` and a `Page` table in your own `.fbs`):

```fbs
table Page { next_page: string; previous_page: string; }

table ListFeedbackRequest (paginated) {
  page: string;          // opaque cursor
  page_size: uint;       // 0 = the pager's default; capped at its max
  author: string;        // every other field is a filter
  order: FeedbackOrder;
}

table ListFeedbackResponse (paginated) {
  items: [Feedback];
  page: Page;
  applied: ListFeedbackRequest;   // optional: the filters this page used
}
```

Build one `Pager` at boot, keep it in your context, and call it from an
ordinary `POST` route (a `GET` route decodes its body from `{}`):

```rust
let pager = Pager::new(secret).default_page_size(50).max_page_size(200);

#[route("/feedback/list")]
async fn list_feedback(
    req: Request<ListFeedbackRequest, Arc<AppCtx>>,
) -> Result<Response<ListFeedbackResponse>, FlatbedRouteError> {
    let caller = req.header("x-user-id").unwrap_or_default().as_bytes().to_vec();
    let page = req.ctx.pager.page(&req, &caller, |q| req.ctx.repo.list(q)).await?;
    Ok(Response::ok(page))
}
```

The closure gets a `ListQuery { request, direction, after, limit }` and returns
up to `limit` rows, each paired with its key `K` (any serde type). `K` must be
a strict total order matching the `ORDER BY` of every order the request can
select — end it with a unique tie-breaker — and immutable per row. For
`Direction::Backward` flip the `ORDER BY` and the comparison; flatbed reverses
the rows back. A cursor is signed (HMAC-SHA256 over the method, the concrete
path, and the caller binding), **not encrypted**, and works across JSON and
FlatBuffer calls. A bad cursor is `400 INVALID_CURSOR`; a cursor sent with
filters is `400 CURSOR_WITH_FILTERS`. Appending a filter field keeps old
cursors valid; changing the shape of `K` invalidates them. Optional number
filters are enums whose first variant is `Any = 0`. The same call works in a
`#[nats_route]`, bound to the concrete subject.

## Answering NATS subjects (optional)

With the `nats` feature, `#[nats_route]` answers core-NATS request-reply on a
subject the same way `#[route]` answers an HTTP path — same `Request`, same
`Response`, same `FlatbedRouteError`, same two wire formats:

```rust
#[nats_route("plonk.ground.report.worldstate", queue = "ground")]
async fn ingest(req: Request<WorldStateDigest, Arc<Ctx>>)
    -> Result<Response<Ack>, FlatbedRouteError>
{
    req.ctx.store(&req.body).await?;
    Ok(Response::ok(Ack { accepted: true }))
}

// A {token} segment subscribes as a NATS wildcard and reaches the handler
// as a named param.
#[nats_route("plonk.satellite.{id}.call.status")]
async fn status(req: Request<StatusQuery, Arc<Ctx>>)
    -> Result<Response<SatelliteStatus>, FlatbedRouteError>
{
    Ok(Response::ok(req.ctx.status_of(req.param("id").unwrap_or_default()).await?))
}
```

Each responder is discovered through `inventory` (declaring the module is
enough) and runs as a worker that subscribes on the context's client, so the
context type must implement `HasNatsClient`. A `queue` group makes one replica
answer each request, which is how these scale horizontally; without one, every
replica answers every request.

**Every request is answered.** The request's `Content-Type` picks the encoding
for both directions (FlatBuffers when absent). A handler error comes back as a
reply carrying `x-error-code`, `x-error-message`, and `x-error-status` — as do
an undecodable payload and a panicking handler — so a requester's timeout never
means its request was rejected, only that the subject was unreachable or the
handler never returned.

## Asking on NATS subjects (optional)

`typed_request` is the other side of that contract: it encodes a body, waits
for the reply, and decodes it into the type the call site binds.

```rust
use flatbed::NatsRequestExt;

let status: SatelliteStatus = ctx.nats
    .typed_request("plonk.satellite.x07.call.status", &StatusQuery::default())
    .timeout(Duration::from_secs(2))
    .await?;
```

FlatBuffers unless `.encoding(NatsEncoding::Json)` says otherwise, in both
directions; five seconds unless `.timeout(...)` says otherwise. A handler's
rejection comes back as `NatsRequestError::Reply` carrying the
`FlatbedRouteError` the handler returned, so the responder's status and code
survive the hop — and `?` inside an HTTP handler propagates it, mapping an
unreachable subject to `502` and a silent one to `504`. Nothing subscribed is
`NoResponders`, distinct from the `Timeout` a responder that never answers
produces.

## Holding the NATS connection (optional)

`Connector` owns the connection lifecycle a boot function would otherwise
hand-roll, and reports the connection's state into readiness.

```rust
Flatbed::run(config, |cfg| async move {
    let nats = flatbed::nats::Connector::new("nats://broker:4222")
        .credentials_file("/etc/nats/user.creds")
        .readiness(cfg.readiness.gate("nats"))
        .connect_with_retry()
        .await?;

    Ok(AppContext { nats })
})
.await
```

The first connect is retried with a capped, jittered backoff under a bounded
budget, so a broker that has not started yet is waited out while a
misconfigured address still fails the boot instead of hanging forever. A
credentials file is read at connect time, so a missing secret mount is a
connect error rather than a panic at startup.

Each attempt is capped (`attempt_timeout`, 5s by default) so a dial that hangs
because the listener is not up yet is abandoned for a fresh one instead of
spending the whole budget. `inbox_prefix` replaces `_INBOX` for request
replies, for brokers whose credentials only allow subscribing under a
namespace.

Readiness is two things: the one-shot boot latch, and any number of *gates*.
A gate is a named dependency that can come and go for the life of the process
— `/readyz` returns 200 only when the boot latch is set and every gate is
ready, and names the blocking gates in its 503 body.

A closed gate 503s the whole HTTP surface, not just `/readyz`: declared
routes and static files alike, the way they already do during boot, so
readiness stays one notion rather than two that can disagree. Size a gate
accordingly — gating on NATS takes the SPA and every unrelated route down
with it, which is right for a service that cannot do its job without the
broker and wrong for one that can. Workers are the exception: they keep
running behind a closed gate, since the worker re-establishing a dependency
would otherwise be gated on itself.

The connector opens the gate it is given while connected and closes it while
disconnected, draining, or closed, so a dropped broker connection takes the
pod out of its Service endpoints for the interval it is down. A link that
closes its socket is noticed at once; one that dies silently — a partition, a
dropped conntrack entry — is noticed a few ping intervals later, so budget
tens of seconds there rather than none. Reconnection is unbounded: a broker
that is away for an hour is waited out rather than giving up on the pod.
Nothing registers a gate on your behalf — a service with no gates behaves
exactly as before.

## Background workers

A registered worker runs for the life of the process, and the supervisor makes
sure a dead one is never invisible. Returning `Err` or panicking logs the
reason, marks `/healthz` unhealthy and starts graceful shutdown; returning
`Ok(())` logs and marks the process unhealthy, because a worker that finished
is a job that stopped being done. One-shot initialisation belongs in the boot
function passed to `Flatbed::run`, which already runs before traffic arrives.

A `Worker` that only has work in some deployments says so with `enabled`,
checked once against the application context before the worker would start:

```rust
impl flatbed::Worker for CorednsReplicas {
    fn enabled(&self, ctx: &AppContext) -> bool {
        ctx.config.provider == Provider::K3s
    }

    // ...
}
```

It defaults to `true`. A worker it rejects is never started, its `drain` never
runs, the process stays healthy, and the worker is reported as `disabled`; the
startup log names it.

Kubernetes stays the outer supervisor. Where a pod restart per blip is too
blunt — a WAN connection holder riding out a broker outage — set the worker's
`RESTART` const and it is re-run in place instead:

```rust
impl flatbed::Worker for ConnKeeper {
    const NAME: &'static str = "conn-keeper";
    const RESTART: Option<flatbed::RestartPolicy> = Some(
        flatbed::RestartPolicy::backoff(
            Duration::from_secs(1),
            Duration::from_secs(60),
        ),
    );

    // ...
}
```

Every worker trait carries it, defaulting to `None`, so opting in is one line
in the impl block and the `register_*!` macros stay pure `(Type, Context)`
registration.

Backoff doubles from the floor to the cap, jittered so replicas that saw the
same outage do not reconnect in lockstep, and a run that lasts at least the cap
counts as a recovery. Ten consecutive restarts are allowed
(`.max_restarts(n)` to change it); the next exit escalates to the loud path.
Any worker that is not running is named on its own line in the `/healthz` body,
so a failing probe names the worker behind it, and on a telemetry backend that
supports labelled gauges each worker's state — `running`, `backing-off`,
`failed`, `disabled` — is also a `flatbed_worker_state` series in `/metrics`.

Each `register_*!` macro also registers the worker trait's `drain`, which the
shutdown path calls once the server stops accepting connections; it defaults to
a no-op.

### Local queues

A `LocalQueueWorker` carries out requests that other parts of the process
enqueue, strictly one at a time, from a bounded queue held in memory. Nothing
is persisted, so it suits level-triggered producers such as reconcilers, which
resend whatever they still need after a restart. The context owns the queue:
`FlatbedContext` implements `HasLocalQueues`, so a producer enqueues with
`ctx.local_queue::<W>().send(msg)` and asks where a request stands with
`.status(&key)`, with no field or wiring in the app. Register the worker
with `register_local_queue_worker!`.

Sending a key that is already queued keeps the queued entry, its place, its
payload and its attempt count; the key being handled is not queued, so a
resend during handling runs again afterwards. `Retry` sends the message to the
back of the line, and none of the outcomes touch health.

A message that keeps failing is set aside as a dead letter and the line moves
on: a `Retry` on the `MAX_ATTEMPTS`th attempt, a `handle` outrunning
`HANDLE_TIMEOUT`, an `Err`, or a panic. Both limits default to none; an `Err`
or a panic always sets the message aside. The worker's `dead_letter` hook runs
in the line, under its own `HANDLE_TIMEOUT`, before the next message starts,
and defaults to logging. While a key is set aside, `send` returns
`SendError::DeadLettered` and `status` reports the `DeadLetter`; `requeue`
puts it back in line with its attempts reset, and `forget` drops it. At most
`DEAD_LETTER_CAPACITY` (256) are kept; past it the oldest is evicted.

With the `k8s` feature, messages are handled only while the process leads,
after a `SETTLE` pause on each acquisition that lets a request the previous
leader sent land first, and the queue and the dead letters are discarded when
leadership is lost.

## Reporting errors (optional)

A panicking route handler is caught and answered with a `500` whose code is
`PANIC`, carrying the request's `x-request-id`, on HTTP the same as on NATS.

For Sentry and servers speaking its protocol, the `sentry` feature ships a
ready reporter (see [below](#sentry-glitchtip-bugsink)). For any other error
tracker, implement `ErrorReporter` and hand it to the config:

```rust
struct Tracker;

impl flatbed::ErrorReporter for Tracker {
    fn route_error(&self, failure: &flatbed::RouteFailure<'_>) { /* a 5xx answer */ }
    fn panic(&self, panic: &flatbed::PanicReport<'_>) { /* route or worker panic */ }
    fn worker_failure(&self, failure: &flatbed::WorkerFailure<'_>) { /* worker Err */ }
}

let config = FlatbedConfig::new("My API").with_error_reporter(Arc::new(Tracker));
```

flatbed reports every 5xx a route answers (HTTP or NATS — never a 4xx), every
panic it catches, and every worker failure with the worker's typed
`FlatbedWorkerError`; the reporter's `flush` runs when graceful shutdown starts.
Reports name the route template, concrete path or subject, status, error code,
message, and request id — never headers, query strings, or bodies. With a
reporter configured, `Flatbed::run` also installs a panic hook that captures a
backtrace for each panic report and then calls the hook installed before it; a
hook the service installs afterwards replaces it, and panics then arrive without
a backtrace.

### Sentry, GlitchTip, Bugsink

With the `sentry` feature, `flatbed::sentry::SentryReporter` sends those
reports to any server that ingests Sentry events: Sentry itself, GlitchTip, or
Bugsink.

```rust
use flatbed::sentry::SentryReporter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

let reporter = Arc::new(SentryReporter::from_env());
tracing_subscriber::registry()
    .with(tracing_subscriber::fmt::layer())
    .with(reporter.layer())
    .init();
let config = FlatbedConfig::new("My API").with_error_reporter(reporter);
```

`from_env()` reads `SENTRY_DSN`, `SENTRY_ENVIRONMENT`, `SENTRY_RELEASE`, and
`SENTRY_TAGS`: a comma-separated `key=value` list (say
`SENTRY_TAGS=namespace=shop,cluster=eu-1`) added to every event, the reporter's
and the tracing layer's alike, that does not already carry that tag. A pair
without `=` or with an empty key is skipped with a note on stderr.
Without a DSN it does nothing: no client, no thread, no network. Call it first
thing in `main` and keep the reporter alive; dropping it flushes the client.
flatbed also flushes it (up to 2 s) when graceful shutdown starts.

What is sent:

- each 5xx answer as an event whose exception is the error code and message,
  tagged `transport`, `method`, `route` (the template), `status`, `code`, and
  `request_id`, with the concrete path as extra data;
- each caught panic with the message and the backtrace as its stacktrace
  (tagged like a route, or `worker` for a worker);
- each worker failure, with the returned `FlatbedWorkerError` as the
  exception, tagged `worker`, `code`, and `restarts_exhausted`;
- OS, device, and Rust runtime contexts.

What is not: request headers, query strings, bodies, client IPs, or any other
default PII (`send_default_pii` is off). Sentry's own panic handler stays off,
since flatbed catches panics and its hook supplies the backtrace.

`layer()` is an optional `tracing` layer for the same client: `error!` events
become Sentry events and `warn!`/`info!` events become breadcrumbs. flatbed's
own failure logs carry `flatbed.reported = true`, so the layer keeps them as
breadcrumbs instead of sending each failure twice. `with_logs()` also sends
those events as Sentry Logs.

To try it locally against Bugsink, run the [`sentry` example](examples/sentry)
or start Bugsink alone (the superuser must be an email address):

```bash
docker run -d -p 8000:8000 -e SECRET_KEY=$(openssl rand -hex 32) \
  -e CREATE_SUPERUSER=admin@example.com:admin -e PORT=8000 bugsink/bugsink
```

Log in at `http://localhost:8000`, create a team and a project, and start the
service with the project's DSN in `SENTRY_DSN`.

## Crates

| Crate | Purpose |
|---|---|
| [`flatbed`](crates/flatbed) | HTTP server, route registry, optional telemetry / OpenAPI / NATS / Kubernetes / pagination / Sentry feature gates |
| [`flatbed_macros`](crates/flatbed_macros) | `#[route]` and `#[nats_route]` procedural macros |
| [`flatbed_build`](crates/flatbed_build) | Build-time FlatBuffer codegen and the `flatbed` CLI tool (`cargo install flatbed_build` ships the binary) |

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  http://www.apache.org/licenses/LICENSE-2.0)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or
  http://opensource.org/licenses/MIT)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
