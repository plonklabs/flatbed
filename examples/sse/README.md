# sse

Server-sent events with `Response::stream`: the reply is sent chunk by chunk
as a `Stream<Item = Result<Bytes, E>>` yields it, instead of being buffered.

```rust
#[route("/events", method = "GET", produces = "text/event-stream")]
async fn events(_req: Request<Passthrough>) -> Result<Response<()>, FlatbedRouteError> {
    Ok(Response::stream("text/event-stream", ticks()))
}
```

`produces` names the media type in `/openapi.json`, which can't infer it from a
stream. The route takes `Request<Passthrough>` because it has no body to decode.

## Run

```bash
cargo run

# One tick a second, each printed as it arrives:
curl -N localhost:8080/events
# → id: 1
#   event: tick
#   data: {"n":1}
#   ...
```

Stop `curl` mid-stream: the server drops the stream and logs `stream ended`
with `outcome=disconnected` and the bytes sent so far. Let it run to the end
and the line says `outcome=completed`.

No `flatc` needed: the example has no schema. Or with Docker:

```bash
docker compose up --build
```
