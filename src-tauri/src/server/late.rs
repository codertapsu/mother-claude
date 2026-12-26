//! Answers that take their time: an extension of 200 MB that comes from
//! GitHub, a plugin whose marketplace is cloned first.
//!
//! A window gives up a request it hears nothing of for a minute (WebKit does,
//! and so the app's own window on a Mac). What is not done after [`SOON`]
//! begins to answer all the same: `200`, a space every few seconds, and at
//! last the JSON it would have been — JSON may have spaces before it. A
//! failure cannot change the status any more: it is `{"lateError": {"status",
//! "error": {…}}}`, which the page's client turns back into the error it is.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde_json::{json, Value};
use tokio::task::{AbortHandle, JoinHandle};

use super::error::{ApiError, ApiResult};

const SOON: Duration = Duration::from_secs(15);
const BEAT: Duration = Duration::from_secs(10);

/// What becomes of the work when nobody waits for it any more (a request ends
/// with its connection).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unheard {
    /// It ends too: a download nobody wants.
    Ends,
    /// It goes on: half of a change helps nobody.
    GoesOn,
}

/// Ends the work when it is dropped with it.
struct Listener(Option<AbortHandle>);

impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(work) = self.0.take() {
            work.abort();
        }
    }
}

/// Answer with what `run` comes to, however long that takes.
pub async fn answer(
    unheard: Unheard,
    run: impl std::future::Future<Output = ApiResult<Value>> + Send + 'static,
) -> Response {
    answer_after(SOON, BEAT, unheard, run).await
}

async fn answer_after(
    soon: Duration,
    beat: Duration,
    unheard: Unheard,
    run: impl std::future::Future<Output = ApiResult<Value>> + Send + 'static,
) -> Response {
    let mut work = tokio::spawn(run);
    let listener = Listener((unheard == Unheard::Ends).then(|| work.abort_handle()));
    if let Ok(done) = tokio::time::timeout(soon, &mut work).await {
        return match outcome(done) {
            Ok(v) => axum::Json(v).into_response(),
            Err(e) => e.into_response(),
        };
    }
    let next = move |state: Option<(JoinHandle<ApiResult<Value>>, Listener)>| async move {
        let (mut work, listener) = state?;
        let Ok(done) = tokio::time::timeout(beat, &mut work).await else {
            let still = Bytes::from_static(b" ");
            return Some((Ok::<_, Infallible>(still), Some((work, listener))));
        };
        let v = outcome(done).unwrap_or_else(|e| late_error(&e));
        Some((Ok(Bytes::from(v.to_string())), None))
    };
    let mut answer = Response::new(Body::from_stream(stream::unfold(
        Some((work, listener)),
        next,
    )));
    let headers = answer.headers_mut();
    let json = HeaderValue::from_static("application/json");
    headers.insert(header::CONTENT_TYPE, json);
    // Compressed, the spaces would wait for more.
    let plain = HeaderValue::from_static("identity");
    headers.insert(header::CONTENT_ENCODING, plain);
    answer
}

fn outcome(done: Result<ApiResult<Value>, tokio::task::JoinError>) -> ApiResult<Value> {
    done.map_err(|e| ApiError::internal(e.to_string()))?
}

fn late_error(e: &ApiError) -> Value {
    let error = e.body()["error"].take();
    json!({ "lateError": { "status": e.status.as_u16(), "error": error } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    const MS: Duration = Duration::from_millis(1);

    async fn body(r: Response) -> String {
        let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn what_is_done_soon_answers_as_ever() {
        let r = answer(Unheard::Ends, async { Ok(json!({"a": 1})) }).await;
        assert_eq!(r.status(), 200);
        assert_eq!(body(r).await, r#"{"a":1}"#);
        let r = answer(Unheard::Ends, async { Err(ApiError::conflict("x", "no")) }).await;
        assert_eq!(r.status(), 409);
    }

    #[tokio::test]
    async fn what_takes_longer_is_heard_of_meanwhile() {
        let slow = |v: ApiResult<Value>| async move {
            tokio::time::sleep(MS * 120).await;
            v
        };
        let r = answer_after(MS * 5, MS * 20, Unheard::GoesOn, slow(Ok(json!({"a": 1})))).await;
        assert_eq!(r.status(), 200);
        let text = body(r).await;
        assert!(text.starts_with("  "), "{text:?}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v, json!({"a": 1}));

        let refused = ApiError::conflict("confirm_command", "Read it").with("sha256", "ab");
        let r = answer_after(MS * 5, MS * 20, Unheard::GoesOn, slow(Err(refused))).await;
        let v: Value = serde_json::from_str(&body(r).await).unwrap();
        assert_eq!(
            v,
            json!({"lateError": {"status": 409, "error":
                {"code": "confirm_command", "message": "Read it", "sha256": "ab"}}})
        );
    }

    #[tokio::test]
    async fn only_a_change_goes_on_unheard() {
        for (unheard, goes_on) in [(Unheard::GoesOn, true), (Unheard::Ends, false)] {
            let done = Arc::new(AtomicBool::new(false));
            let set = done.clone();
            let run = async move {
                tokio::time::sleep(MS * 60).await;
                set.store(true, Ordering::SeqCst);
                Ok(Value::Null)
            };
            // Its window is closed once it began to answer.
            drop(answer_after(MS * 5, MS * 5, unheard, run).await);
            tokio::time::sleep(MS * 150).await;
            assert_eq!(done.load(Ordering::SeqCst), goes_on, "{unheard:?}");
        }
    }
}
