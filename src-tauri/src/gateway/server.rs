use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::extract::DefaultBodyLimit;
use tokio::sync::RwLock as AsyncRwLock;
use tokio::task::JoinHandle;
use tower_http::trace::TraceLayer;

use crate::error::{AppError, AppResult};
use crate::state::SharedState;

use super::handlers;

pub struct GatewayHandle {
    running: AtomicBool,
    shutdown: AsyncRwLock<Option<tokio::sync::oneshot::Sender<()>>>,
    task: AsyncRwLock<Option<JoinHandle<()>>>,
}

impl GatewayHandle {
    pub fn new() -> Self {
        Self {
            running: AtomicBool::new(false),
            shutdown: AsyncRwLock::new(None),
            task: AsyncRwLock::new(None),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub async fn start(&self, state: SharedState) -> AppResult<()> {
        if self.is_running() {
            return Ok(());
        }

        let settings = state.settings();
        let addr: SocketAddr = format!("{}:{}", settings.bind_address, settings.gateway_port)
            .parse()
            .map_err(|err| AppError::Gateway(format!("Invalid bind address: {err}")))?;

        let app = Router::new()
            .merge(handlers::routes())
            .layer(DefaultBodyLimit::max(100 * 1024 * 1024)) // 100 MiB
            .layer(TraceLayer::new_for_http())
            .with_state(state);

        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|err| AppError::Gateway(format!("Failed to bind {addr}: {err}")))?;

        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();

        let running_flag = Arc::new(AtomicBool::new(true));
        let flag_clone = running_flag.clone();

        let handle = tokio::spawn(async move {
            let server = axum::serve(listener, app).with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            });

            if let Err(err) = server.await {
                tracing::error!("Gateway server error: {err}");
            }

            flag_clone.store(false, Ordering::SeqCst);
        });

        *self.shutdown.write().await = Some(shutdown_tx);
        *self.task.write().await = Some(handle);
        self.running.store(true, Ordering::SeqCst);

        Ok(())
    }

    pub async fn stop(&self) -> AppResult<()> {
        if !self.is_running() {
            return Ok(());
        }

        if let Some(tx) = self.shutdown.write().await.take() {
            let _ = tx.send(());
        }

        if let Some(task) = self.task.write().await.take() {
            let _ = task.await;
        }

        self.running.store(false, Ordering::SeqCst);
        Ok(())
    }
}

impl Default for GatewayHandle {
    fn default() -> Self {
        Self::new()
    }
}
