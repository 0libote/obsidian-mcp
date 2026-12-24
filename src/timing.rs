use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use http_body::{Body as HttpBody, Frame, SizeHint};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    pin::Pin,
    sync::{Arc, Mutex, OnceLock},
    task::{Context, Poll, ready},
    time::Instant,
};

#[derive(Clone, Default)]
pub struct History(Arc<Mutex<VecDeque<Value>>>);

impl History {
    pub fn recent(&self) -> VecDeque<Value> {
        self.0.lock().unwrap().clone()
    }
}

// Each stateless rmcp service handles one HTTP request, even when it spawns the handler.
#[derive(Default)]
pub struct Handler {
    start: OnceLock<Instant>,
    end: OnceLock<Instant>,
}

impl Handler {
    pub fn enter(&self) -> HandlerGuard<'_> {
        self.start.get_or_init(Instant::now);
        HandlerGuard(self)
    }
}

pub struct HandlerGuard<'a>(&'a Handler);

impl Drop for HandlerGuard<'_> {
    fn drop(&mut self) {
        self.0.end.get_or_init(Instant::now);
    }
}

struct RequestTimer {
    start: Instant,
    history: History,
    handler: Arc<Handler>,
    response: Option<(u16, Instant)>,
    outcome: &'static str,
}

impl Drop for RequestTimer {
    fn drop(&mut self) {
        let end = Instant::now();
        let elapsed = |t: Instant| t.duration_since(self.start).as_micros();
        let start = self.handler.start.get().copied().filter(|t| *t <= end);
        let finish = self.handler.end.get().copied().filter(|t| *t <= end);
        let sample = json!({
            "status": self.response.map(|(code, _)| code),
            "outcome": self.outcome,
            "preHandlerUs": start.map(elapsed),
            "handlerUs": start.zip(finish).map(|(a,b)| b.duration_since(a).as_micros()),
            "transportUs": finish.map(|t| end.duration_since(t).as_micros()),
            "responseReadyUs": self.response.map(|(_, t)| elapsed(t)),
            "totalUs": elapsed(end),
        });
        let mut history = self.history.0.lock().unwrap();
        if history.len() == 64 {
            history.pop_front();
        }
        history.push_back(sample);
    }
}

pub async fn track(State(history): State<History>, mut req: Request, next: Next) -> Response {
    if req.uri().path() != "/mcp" {
        return next.run(req).await;
    }
    let mut timer = RequestTimer {
        start: Instant::now(),
        history,
        handler: Default::default(),
        response: None,
        outcome: "dropped",
    };
    req.extensions_mut().insert(timer.handler.clone());
    let response = next.run(req).await;
    timer.response = Some((response.status().as_u16(), Instant::now()));
    if response.body().is_end_stream() {
        timer.outcome = "complete";
        return response;
    }
    response.map(|inner| {
        Body::new(TimedBody {
            inner,
            timer: Some(timer),
        })
    })
}

struct TimedBody {
    inner: Body,
    timer: Option<RequestTimer>,
}

impl HttpBody for TimedBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let frame = ready!(Pin::new(&mut self.inner).poll_frame(cx));
        let failed = matches!(frame, Some(Err(_)));
        if (failed || frame.is_none() || self.inner.is_end_stream())
            && let Some(mut timer) = self.timer.take()
        {
            timer.outcome = if failed { "body_error" } else { "complete" };
        }
        Poll::Ready(frame)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, middleware::from_fn_with_state, routing::get};
    use std::future::poll_fn;
    use tower::ServiceExt;

    #[tokio::test]
    async fn cancellation_before_response_has_no_status() {
        let history = History::default();
        let app = Router::new()
            .route("/mcp", get(std::future::pending::<Response>))
            .layer(from_fn_with_state(history.clone(), track));
        let req = Request::get("/mcp").body(Body::empty()).unwrap();
        tokio::select! {
            biased;
            _ = app.oneshot(req) => panic!("unexpected response"),
            _ = std::future::ready(()) => {}
        }
        let samples = history.recent();
        assert_eq!(samples.len(), 1);
        assert_eq!(samples[0]["outcome"], "dropped");
        assert!(samples[0]["status"].is_null());
        assert!(samples[0]["responseReadyUs"].is_null());
    }

    struct Stream {
        first: bool,
        fail: bool,
    }

    impl HttpBody for Stream {
        type Data = Bytes;
        type Error = std::io::Error;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
            if std::mem::take(&mut self.first) {
                Poll::Ready(Some(Ok(Frame::data(Bytes::from_static(b"first")))))
            } else if self.fail {
                Poll::Ready(Some(Err(std::io::Error::other("private"))))
            } else {
                Poll::Ready(None)
            }
        }
    }

    #[tokio::test]
    async fn stream_records_once_at_completion_error_or_drop() {
        let history = History::default();
        for (i, outcome) in ["dropped", "body_error", "complete"]
            .into_iter()
            .enumerate()
        {
            let app = Router::new()
                .route(
                    "/mcp",
                    get(move || async move {
                        Body::new(Stream {
                            first: true,
                            fail: outcome == "body_error",
                        })
                    }),
                )
                .layer(from_fn_with_state(history.clone(), track));
            let req = Request::get("/mcp").body(Body::empty()).unwrap();
            let mut body = app.oneshot(req).await.unwrap().into_body();
            let mut frame = |cx: &mut Context<'_>| Pin::new(&mut body).poll_frame(cx);
            let first = poll_fn(&mut frame).await.unwrap().unwrap();
            assert_eq!(first.into_data().unwrap(), "first");
            assert_eq!(history.recent().len(), i);
            if outcome == "body_error" {
                assert!(poll_fn(&mut frame).await.unwrap().is_err());
            } else if outcome == "complete" {
                assert!(poll_fn(&mut frame).await.is_none());
            }
            drop(body);
            let samples = history.recent();
            assert_eq!(samples.len(), i + 1);
            assert_eq!(samples[i]["outcome"], outcome);
            assert!(!samples[i].to_string().contains("private"));
        }
    }
}
