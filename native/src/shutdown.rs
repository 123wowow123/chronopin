// One process serves one listener. Late SSE subscriptions also see the drain.
use std::{future::IntoFuture, io, time::Duration};
use tokio::sync::watch;

const GRACE: Duration = Duration::from_secs(15);
static DRAIN: std::sync::LazyLock<watch::Sender<bool>> =
    std::sync::LazyLock::new(|| watch::Sender::new(false));

async fn wait(mut rx: watch::Receiver<bool>) {
    let _ = rx.wait_for(|stopping| *stopping).await;
}
pub(crate) async fn draining() {
    wait(DRAIN.subscribe()).await
}

pub(crate) async fn serve(listener: tokio::net::TcpListener, app: axum::Router) -> io::Result<()> {
    // Register before accepting any connections. A failed registration is a
    // startup error, not a successful shutdown.
    #[cfg(unix)]
    let signal = {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;
        async move {
            tokio::select! {
                _ = term.recv() => "SIGTERM",
                _ = interrupt.recv() => "SIGINT",
            }
        }
    };
    #[cfg(not(unix))]
    let signal = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            eprintln!("Ctrl-C listener failed: {error}");
        }
        "Ctrl-C"
    };
    println!("Chronopin listening on {}", listener.local_addr()?);
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(draining());
    bounded(server, signal, &DRAIN, GRACE).await
}

async fn bounded(
    server: impl IntoFuture<Output = io::Result<()>>,
    signal: impl Future<Output = &'static str>,
    drain: &watch::Sender<bool>,
    grace: Duration,
) -> io::Result<()> {
    let server = server.into_future();
    tokio::pin!(server);
    tokio::select! {
        result = &mut server => return result,
        name = signal => {
            drain.send_replace(true);
            eprintln!("Received {name}, draining requests for up to {grace:?}");
        }
    }
    tokio::time::timeout(grace, server).await.map_err(|_| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "HTTP drain timed out, closing remaining connections",
        )
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{StreamExt, stream};

    #[tokio::test]
    async fn ends_idle_stream_and_completes_pending_response() {
        let (tx, rx) = watch::channel(false);
        let sse = stream::pending::<()>().take_until(wait(rx));
        let server = async {
            tokio::pin!(sse);
            assert!(sse.next().await.is_none());
            // The request that raced with listener shutdown must not hang.
            wait(tx.subscribe()).await;
            tokio::task::yield_now().await;
            Ok(())
        };
        bounded(server, async { "SIGTERM" }, &tx, Duration::from_secs(1))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn axum_flushes_sse_eof_while_an_inflight_request_finishes() {
        use axum::{
            Router,
            response::sse::{Event, Sse},
            routing::get,
        };
        use std::convert::Infallible;

        let (tx, rx) = watch::channel(false);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (started, ready) = watch::channel(false);
        let stop = rx.clone();
        let app = Router::new()
            .route(
                "/live",
                get(move || async move {
                    let hello =
                        stream::once(async { Ok::<_, Infallible>(Event::default().data("hello")) });
                    Sse::new(hello.chain(stream::pending()).take_until(wait(rx)))
                }),
            )
            .route(
                "/write",
                get(move || async move {
                    started.send_replace(true);
                    wait(stop).await;
                    tokio::task::yield_now().await;
                    "finished"
                }),
            );
        let server = axum::serve(listener, app).with_graceful_shutdown(wait(tx.subscribe()));
        let work = async {
            let client = reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap();
            let mut live = client.get(format!("{base}/live")).send().await.unwrap();
            assert!(live.chunk().await.unwrap().is_some());
            let response = client.get(format!("{base}/write")).send().await.unwrap();
            assert_eq!(response.text().await.unwrap(), "finished");
            assert!(live.chunk().await.unwrap().is_none());
        };
        let signal = async {
            wait(ready).await;
            "SIGTERM"
        };
        let (result, ()) = tokio::join!(bounded(server, signal, &tx, Duration::from_secs(2)), work);
        result.unwrap();
    }

    #[tokio::test]
    async fn idle_or_blocked_connection_cannot_hold_process_open() {
        let (tx, _) = watch::channel(false);
        let err = bounded(
            std::future::pending(),
            async { "SIGINT" },
            &tx,
            Duration::from_millis(10),
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(*tx.borrow());
    }

    #[tokio::test]
    async fn does_not_mask_early_errors_or_time_out_before_signal() {
        let (tx, _) = watch::channel(false);
        let server = async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            Err(io::Error::other("server error"))
        };
        let err = bounded(server, std::future::pending(), &tx, Duration::ZERO)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Other);
        assert!(!*tx.borrow());
    }
}
