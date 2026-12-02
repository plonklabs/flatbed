# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project adheres to semver — except that `0.0.x` releases are treated
as breaking by Cargo's compatibility rules, so every `0.0.x` bump may
contain breaking changes during the pre-1.0 stabilization window.

## [Unreleased]

## [0.0.13] — 2026-12-02

### Added

- `Response::stream(content_type, stream)` sends a reply chunk by chunk as a
  `Stream<Item = Result<Bytes, E>>` yields it, instead of buffering a whole
  body. The response owns the stream, so a client that goes away drops it.
  A HEAD on a streaming route answers without polling the stream and without
  `content-length`. A `#[nats_route]` handler returning one is answered with
  a 500 `STREAM_NOT_SUPPORTED` reply, reported once, and the stream is
  dropped unpolled. New types: `ReplyBody`, `FlatbedBody`, `BoxError`;
  `flatbed::bytes` is re-exported. `examples/sse` serves server-sent events
  with it.
- A streamed reply logs `stream ended` exactly once, with its route, path,
  request id, status, byte count, duration and `outcome`: `completed` when
  the stream ends, `disconnected` when the body is dropped first (the client
  went away), `failed` when the stream yields an `Err`. A failure is reported
  to the `ErrorReporter` as a `RouteFailure` with code `STREAM_ERROR`, the
  status already sent and the error's message, and aborts the transfer: the
  HTTP/1.1 connection closes without the final chunk, the HTTP/2 stream is
  reset.
- A request body limit: `FlatbedConfig::max_request_body(bytes)` service-wide
  and `#[route(.., max_body = ..)]` per route, any constant `usize`
  expression such as `25 * 1024 * 1024`. A body past it is answered `413`
  with code `PAYLOAD_TOO_LARGE`, `x-request-id` and the request's wire
  format: before the body is read when `content-length` declares it, as soon
  as a chunked body grows past it. An early `413` leaves the body unread and
  hyper closes the HTTP/1.1 connection, so a client still sending sees a
  reset; one that sends `Expect: 100-continue` reads the `413` before sending
  a byte. `RouteInfo.max_body` carries the route's limit.
- `Request<Passthrough>`: a route receives the request body as sent, as
  `Passthrough(pub Bytes)`, without decoding it and without a copy after it
  is read. The `415` rule stays: a body needs a JSON or FlatBuffers content
  type. Request bodies go through the new `FromBody` trait, implemented for
  every generated type and for `Passthrough`; `#[nats_route]` refuses
  `Passthrough` at compile time.
- `#[route(.., produces = "text/event-stream, application/json")]` lists a
  raw or streamed route's media types as its `200` in `/openapi.json`, each
  with an opaque schema (`{}` for JSON, a binary string otherwise), in place
  of the typed JSON and FlatBuffers entries. `OpenApiRouteInfo.produces`
  carries it.
- `@plonklabs/flatbed-client` skips an operation whose success response
  sends a media type that is neither JSON nor FlatBuffers, and the CLI names
  each one it skips.
- `FlatbedConfig::shutdown_timeout(Duration)`, 30 s by default
  (`DEFAULT_SHUTDOWN_TIMEOUT`): how long shutdown holds in-flight replies and
  worker drains. `Flatbed::run` previously always used 30 s.
- `TelemetryService::register_u64_counter_vec(name, help, label_names)`, the
  counter twin of `register_u64_gauge_vec`, returning a `CounterVec<u64>`
  whose `inc_by(label_values, value)` logs and skips a label-arity mismatch.
  It defaults to `Err`; `PrometheusTelemetryService` implements it over
  `IntCounterVec` with the service's constant labels.

### Changed

- **BREAKING:** request bodies are limited to 16 MiB by default
  (`DEFAULT_MAX_REQUEST_BODY`), where they were read whole with no limit.
- **BREAKING:** `FlatbedService`'s `Response` is `http::Response<FlatbedBody>`
  (a boxed `UnsyncBoxBody<Bytes, BoxError>`), was `Response<Full<Bytes>>`.
- **BREAKING:** `ResponseParts.body` is a `ReplyBody` (`Full(Vec<u8>)` or
  `Stream(FlatbedBody)`), was `Vec<u8>`. `ResponseParts::ok` and
  `with_status` take `impl Into<ReplyBody>`, so a `Vec<u8>` still works.
- **BREAKING:** `Response::take_raw` is `take_body` and yields a `ReplyBody`.
- **BREAKING:** `AsyncHandlerFn` and `hyper::HandlerFn` take the request
  body as `Bytes`, was `Vec<u8>`; the body reaches the handler without a copy
  after it is read.
- **BREAKING:** `FlatbedConfig` gains public `max_request_body` and
  `shutdown_timeout` fields, `RouteInfo` gains `max_body` and
  `OpenApiRouteInfo` gains `produces`, so struct literals that named every
  field no longer compile. Builders and `#[route]` are unaffected.
- **BREAKING:** `AutoServer::shutdown_timeout(secs)` is gone; the budget is
  `FlatbedConfig::shutdown_timeout`.
- Graceful shutdown holds in-flight replies, streamed or buffered, up to
  `shutdown_timeout` instead of cutting every connection at `SIGTERM`. On
  the signal (or a worker's terminal failure) the listener closes, so new
  connections are refused, and readiness drops in-process through a
  `shutdown` gate, so a request still reaching an open HTTP/2 connection is
  answered `503`. Each open connection gets `graceful_shutdown()`: it takes
  no new requests and finishes the ones it has; one still open past the
  budget is cut. The wait ends when the last connection and worker drain are
  done rather than after a fixed sleep, and the `ErrorReporter` is flushed
  again after it, so a stream that fails during the hold is reported. The
  process exits at most `shutdown_timeout` plus 4 s after the signal.

## [0.0.12] — 2026-11-07

### Added

- `SentryReporter::from_env` reads `SENTRY_TAGS`, a comma-separated
  `key=value` list, and adds those tags to every event that does not already
  carry them. Whitespace around keys and values is trimmed; a pair without `=`
  or with an empty key is skipped with a note on stderr.

## [0.0.11] — 2026-11-03

### Added

- Dead letters for `LocalQueueWorker`. A message is set aside, and the line
  moves on, when a `Retry` comes on the `MAX_ATTEMPTS`th attempt
  (`DeadLetterCause::Exhausted`), `handle` outruns `HANDLE_TIMEOUT`
  (`TimedOut`, the future dropped), or `handle` returns `Err` or panics
  (`Failed`). Both limits default to `None`. Every `handle` call counts as an
  attempt, per key; a retry and a coalesced resend keep the count. The
  `dead_letter` hook runs in the line under its own `HANDLE_TIMEOUT` and
  defaults to logging at error. At most `DEAD_LETTER_CAPACITY` (256) letters
  are kept; past it the oldest is evicted at warn and its key can be sent
  again. `LocalQueueSender::requeue` puts a set-aside key back in line with
  its attempts reset, and `forget` drops it. A leadership loss cancels the
  hook and clears the dead letters and counts with the queue. New types:
  `DeadLetter`, `DeadLetterCause`, `KeyStatus`, `SendError`.

### Changed

- **Breaking:** an `Err` from `LocalQueueWorker::handle` sets the message
  aside as a dead letter instead of logging and dropping it, and a panic in
  `handle` does the same instead of stopping the worker. The panic still
  reaches the error reporter as `PanicSite::Worker`, as does one in the
  `dead_letter` hook.
- **Breaking:** `LocalQueueSender::send` returns `SendError` (`Full` or
  `DeadLettered`, a resend of a set-aside key) instead of `LocalQueueFull`.
- **Breaking:** `LocalQueueSender::position` is replaced by `status`, which
  returns a `KeyStatus`: `InHand`, `Queued(n)` with `Queued(1)` next,
  `DeadLettered(letter)` or `Absent`.
- `futures` is a dependency in every build, not only under `nats` or `k8s`.

### Fixed

- Errors the framework raises after a route matches (`BAD_REQUEST`,
  `BODY_READ_ERROR`, `SERIALIZATION_ERROR`, `HANDLER_ERROR`,
  `INTERNAL_ERROR`) carry `x-request-id` and answer in the request's wire
  format (`x-error-code` / `x-error-message` for FlatBuffer), like route
  errors. A reported 5xx and its response share the request id.

## [0.0.10] — 2026-11-01

### Added

- `LocalQueueWorker`, an in-process worker that handles messages from a
  bounded, keyed queue held in memory, strictly one at a time, registered
  with `register_local_queue_worker!`. Sending a key that is already
  queued coalesces into the queued entry, `LocalQueueResult::Retry` sends
  a message to the back after `RETRY_DELAY`, and an `Err` is logged and
  dropped. Under `k8s` it handles only while leading, waits `SETTLE` at
  each acquisition, and drops the queue on leadership loss. Nothing is
  persisted. Its companion types are `LocalQueueSender` (`send`,
  `position`), `LocalQueueResult` and `LocalQueueFull`.
- `HasLocalQueues`, implemented by `FlatbedContext`: producers reach a
  worker's queue with `ctx.local_queue::<W>()`, with no field or wiring in
  the application context. `LocalQueues` is the per-context store behind
  it.
- `FlatbedContext` is available without the `nats` or `k8s` features.

## [0.0.9] — 2026-10-27

### Added

- `Worker::enabled(&self, ctx: &Self::Context) -> bool`, defaulting to
  `true`: a worker that only has work in some deployments opts out at
  startup instead of returning `Ok(())`. It is evaluated once against the
  application context after boot. A rejected worker is never started, its
  `drain` is skipped, the process stays healthy, it is reported as
  `disabled` in `/healthz` and `flatbed_worker_state`, and one info line
  names it. A panicking check fails the worker like a panicking worker.

### Changed

- **BREAKING:** `WorkerInfo` gains an `enabled: Option<EnabledFn>` field
  and `WorkerState` gains a `Disabled` variant.

## [0.0.8] — 2026-10-25

### Added

- `ErrorReporter` trait and `FlatbedConfig::with_error_reporter`: server
  failures are reported to an injected backend instead of a hard-wired one.
  Route failures answering 5xx over HTTP or NATS (`route_error`), caught
  panics in route handlers and workers with a backtrace (`panic`), and
  worker failures — typed `Err`, `Ok(())` exit, restarts exhausted
  (`worker_failure`) — are reported, never with headers, query strings or
  bodies. A flatbed panic hook is installed only when a reporter is
  configured and chains to the previous hook. `flush(2s)` runs when
  shutdown starts, before the drains. Log lines accompanying a report carry
  `flatbed.reported`.
- `sentry` feature: `flatbed::sentry::SentryReporter` (`from_env`, `layer`,
  `with_logs`), an `ErrorReporter` for Sentry and Sentry-protocol servers
  (GlitchTip, Bugsink). Uses the `ureq` + rustls (ring) transport, so no
  OpenSSL or `ca-certificates` is needed, and sends nothing without a DSN.
  Includes `examples/sentry` and a README section.

### Changed

- **BREAKING:** `#[flatbed::main]` and the hidden `flatbed::tokio` re-export
  are removed. Call `Flatbed::run` from your own `#[tokio::main]`.
- **BREAKING:** the minimum supported Rust version is now 1.88.
- **BREAKING:** an HTTP handler that panics is now caught and answered with
  `500` code `PANIC` and the request's `x-request-id`; before, the panic
  dropped the connection.
- HTTP 5xx answers are now logged (`route failed`).

### Fixed

- The k8s controllers no longer log each reconcile failure twice.

## [0.0.7] — 2026-10-21

### Added

- Cursor pagination. A table marked `(paginated)` in the schema is a list
  request (`page: string`, `page_size: uint`, every other field a typed
  filter) or, when it carries a `Page` field (`next_page`, `previous_page`),
  a list response. Codegen implements the new `flatbed::PageRequest` and
  `flatbed::PageResponse<R>` traits for them, and fails the build with a
  message naming the table when the shape is wrong. List routes are `POST`.
- `pagination` feature (new optional dependencies `hmac`, `sha2`, `base64`):
  `Pager::page` turns a request and a fetch closure over `ListQuery` into a
  `PageResponse`, with `Direction::Forward` / `Backward` paging and a
  default/maximum `page_size`. Cursors are opaque, HMAC-signed, and bound to
  the route and caller; a bad cursor answers `400 INVALID_CURSOR`, and a
  cursor combined with any filter answers `400 CURSOR_WITH_FILTERS`.
- `@plonklabs/flatbed-client` emits paginated list calls for `(paginated)`
  operations.

## [0.0.6] — 2026-10-21

### Added

- Codegen supports FlatBuffer unions of tables. A union field becomes
  `Option<Union>`, a Rust enum with one tuple variant per member, encoded with
  flatc's own discriminator + value layout. In JSON it is flatc's two sibling
  keys, `"<field>_type": "<Variant>"` and `"<field>": { … }`; an absent union
  writes neither, and `"NONE"` reads as absent.
- Codegen supports `(bit_flags)` enums. The field is flatc's `bitflags` type;
  in JSON it is the list of set flag names in declaration order (`[]` for
  none). An unknown name fails deserialization; set bits the schema doesn't
  name are kept by the FlatBuffer codec and fail JSON serialization.
- OpenAPI: a `bit_flags` enum component is an array of its flag names; a union
  component is a `oneOf` of its member tables, and a union field adds the
  `<field>_type` string-enum discriminator beside it. `flatbed::UnionSchema`
  registers unions; `EnumSchema` gains `bit_flags: bool`.

### Changed

- `validate_type_registry` reports a bare name shared across namespaces by
  any two of a table, enum, or union, since they share one OpenAPI component
  namespace. `TypeConflict.kind` is replaced by `first_kind` and
  `second_kind`.
- Table fields named after a Rust keyword (`ref`, `type`, …) generate flatc's
  escaped identifier (`ref_`) and keep the schema name on the JSON wire.
- `@plonklabs/flatbed-client` and `flatbed gen-fb-plugin` emit unions as
  `{ type, value }` and `bit_flags` fields as lists of flag names, in both the
  FlatBuffer and JSON codecs; 64-bit `bit_flags` enums are accepted.

## [0.0.5] — 2026-10-17

### Added

- `Connector::inbox_prefix`: replaces the `_INBOX` prefix of the subjects the
  client subscribes to for request replies, JetStream API calls, and publish
  acks, for broker accounts whose subscribe permissions are scoped to a
  namespace.
- `Connector::attempt_timeout`: bounds a single connect attempt inside the
  connect deadline, so a dial that hangs on a listener that is not up yet is
  abandoned and retried.

## [0.0.4] — 2026-09-12

### Added

- A route answers in the codec the request's `accept` header names
  (`application/json` or `application/x-flatbuffers`); the body is still
  decoded by `content-type`, and an `accept` naming neither leaves the
  response following `content-type` as before. `flatbed::accepted_codec` and
  `flatbed::Codec` are the rule, shared by the route wrapper and the
  `before_request` error path.
- `static_route!(..., no_fallback = ["/api/"])`: mount-relative path prefixes
  under which a miss is a 404 and never the SPA fallback. `StaticRouteInfo` gains
  `no_fallback: &'static [&'static str]`.

## [0.0.3] — 2026-09-12

### Added

- `static_route!(mount = "/", embed = "web/dist", fallback = "index.html")`:
  a static mount over a directory compiled into the binary, for a binary that
  has no image to ship `dist/` in. `embed` is relative to the crate's manifest
  and is exclusive with `dir`; the fallback, content types and cache headers
  are the filesystem mount's. `StaticRouteInfo.dir` is now
  `StaticRouteInfo.source: StaticSource`, `Dir(&str)` or
  `Embedded(&include_dir::Dir)`, and `flatbed` re-exports `include_dir`.
- `flatbed --version` on the `flatbed_build` CLI binary, reporting the
  installed crate version — previously an unrecognized-argument error.
- `#[nats_route]` (feature `nats`): core-NATS request-reply responders, the
  subject-transport sibling of `#[route]`. Handlers take the same
  `Request<T, Arc<C>>` and return the same `Result<Response<U>,
  FlatbedRouteError>`; each is registered through `inventory` and runs as a
  worker that subscribes on the context's client (`HasNatsClient`). Subjects
  can capture `{token}` segments as request params, an optional `queue` group
  spreads requests across replicas, and every request carrying a reply subject
  is answered — a handler error, an undecodable payload, and a panicking
  handler all come back as error replies carrying `x-error-code`,
  `x-error-message`, and `x-error-status`, so a requester's timeout never means
  its request was rejected. Overlapping subjects are rejected at startup, and a
  responder whose subscription ends fails its worker rather than leaving the
  process healthy and the subject silent.
- `Readiness` / `ReadinessGate`: runtime readiness alongside the one-shot boot
  latch. A gate is a named dependency that can come and go after boot; the
  server reports ready only when the boot latch is set and every registered
  gate is. `FlatbedConfig::readiness` carries the registry, so a boot function
  can register a gate from the config it already receives, and `/readyz` names
  the gates holding it down instead of a bare `Not Ready`.
- `flatbed::nats::Connector` (feature `nats`): a managed core-NATS connection.
  Retries the first connect with a capped, jittered backoff under a hard time
  budget, loads credentials inline or from a file read at connect time,
  jitters the client's own reconnect delays, and drives a `ReadinessGate` from
  the connection's state — so a broker that drops takes `/readyz` to 503 for
  the interval it is down, and restores it when the client reconnects. A link
  that closes its socket is noticed at once; a silent partition is noticed
  after a few ping intervals, for which the connector shortens the client's
  default. Reconnection is unbounded; a long broker outage is waited out
  rather than giving up on the process.

### Changed

- A `503` from a user route now distinguishes a boot that has not finished
  (`BOOTING`) from a readiness gate reporting its dependency unusable
  (`NOT_READY`, naming the gates). Readiness now covers the whole HTTP
  surface for gates as it already did for the boot latch: a closed gate 503s
  declared routes and static files, not only `/readyz`.
- **Breaking:** `FlatbedConfig` gains a public `readiness` field, so struct
  literals that named every field no longer compile. Builders are unaffected.
- **Breaking:** `ServiceContext::ready_rx` is renamed `booted_rx`, and
  `ServiceContext::is_ready` now means booted *and* every gate ready. The
  old one-shot meaning is available as the new `is_booted`.

## [0.0.2] — 2026-07-21

### Added

- `static_route!` macro: mount a directory of static files (with SPA
  history-fallback) alongside declared routes, registered through the same
  `inventory` mechanism as `#[route]`.
- `Response::raw(bytes, content_type)`: a raw-bytes response escape hatch that
  emits bytes verbatim under any `Content-Type`, bypassing JSON/FlatBuffer
  serialization (the basis for static serving and any HTML/CSV/image handler).
- Type-complete OpenAPI: a runtime type registry (`inventory`) records every
  generated table and enum — not just route I/O types — and `build_json_schema`
  is now a recursive `$ref`-based builder. Nested-only tables become resolvable
  components, enums and arrays render correctly, integer widths carry a
  `format`, and each property carries `x-fbs-*` vendor extensions so the exact
  wire layout is recoverable from the spec alone.
- Declared FlatBuffer field defaults surface as serde defaults on the generated
  structs, so an omitted field round-trips through its schema default.
- `flatbed gen-fb-plugin` CLI subcommand: pulls a served OpenAPI spec (or reads
  one from a file), reflects local `.fbs` schemas, validates they agree, and
  generates a zero-dependency TypeScript FlatBuffer client — `types.ts`
  (interfaces + numeric enums), `codec.ts` (per-table encode/decode over the
  `flatbuffers` runtime, byte-verified against the Rust codec), and `client.ts`
  (a `fetch` client with one method per route that talks
  `application/x-flatbuffers`).
- `examples/` folder with runnable flatbed services, including static-asset and
  raw-response examples.

### Changed

- **Breaking:** the telemetry config now reads `FLATBED_SERVICE_NAME`,
  `FLATBED_SERVICE_ADDRESS`, and `FLATBED_TELEMETRY_PORT` environment
  variables, renamed from their `PLONK_*` predecessors. Update any
  deployment that set the old names.

## [0.0.1] — 2026-06-26

### Added

- Initial extraction from `plonklabs/plonk` as a standalone repository
  on crates.io. Carries the framework's existing surface: the `#[route]`
  / `#[worker]` macros, the FlatBuffer codegen helper, the Hyper-backed
  server, and the optional `openapi` / `telemetry` / `nats` / `k8s`
  feature gates.

[Unreleased]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.13...HEAD
[0.0.13]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.12...flatbed-v0.0.13
[0.0.12]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.11...flatbed-v0.0.12
[0.0.11]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.10...flatbed-v0.0.11
[0.0.10]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.9...flatbed-v0.0.10
[0.0.9]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.8...flatbed-v0.0.9
[0.0.8]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.7...flatbed-v0.0.8
[0.0.7]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.6...flatbed-v0.0.7
[0.0.6]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.5...flatbed-v0.0.6
[0.0.5]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.4...flatbed-v0.0.5
[0.0.4]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.3...flatbed-v0.0.4
[0.0.3]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.2...flatbed-v0.0.3
[0.0.2]: https://github.com/plonklabs/flatbed/compare/flatbed-v0.0.1...flatbed-v0.0.2
[0.0.1]: https://github.com/plonklabs/flatbed/releases/tag/flatbed-v0.0.1
