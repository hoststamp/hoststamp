// SPDX-License-Identifier: FSL-1.1-ALv2

use crate::{AppMode, AtomicContext, LOG_TARGET, app_with_mode};
use hoststamp_core::{auth::ApiAuthConfig, generator::GenerateOptions};
use std::net::SocketAddr;
use tokio::{net::TcpListener, signal};

pub async fn serve(addr: SocketAddr, generate: GenerateOptions) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    serve_with_shutdown_with_options(listener, generate, shutdown_signal()).await
}

pub async fn serve_with_atomic(
    addr: SocketAddr,
    generate: GenerateOptions,
    atomic: AtomicContext,
    auth: ApiAuthConfig,
) -> std::io::Result<()> {
    serve_with_atomic_and_mode(addr, generate, atomic, auth, AppMode::All).await
}

pub async fn serve_with_atomic_and_mode(
    addr: SocketAddr,
    generate: GenerateOptions,
    atomic: AtomicContext,
    auth: ApiAuthConfig,
    mode: AppMode,
) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    serve_with_shutdown_with_options_and_atomic(
        listener,
        generate,
        Some(atomic),
        auth,
        mode,
        shutdown_signal(),
    )
    .await
}

pub async fn serve_with_shutdown<F>(listener: TcpListener, shutdown: F) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    serve_with_shutdown_with_options(listener, GenerateOptions::default(), shutdown).await
}

pub async fn serve_with_shutdown_with_options<F>(
    listener: TcpListener,
    generate: GenerateOptions,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    serve_with_shutdown_with_options_and_atomic(
        listener,
        generate,
        None,
        ApiAuthConfig::default(),
        AppMode::All,
        shutdown,
    )
    .await
}

pub async fn serve_with_shutdown_with_options_and_atomic<F>(
    listener: TcpListener,
    generate: GenerateOptions,
    atomic: Option<AtomicContext>,
    auth: ApiAuthConfig,
    mode: AppMode,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let bound = listener.local_addr()?;
    tracing::info!(target: LOG_TARGET, %bound, "hoststamp listening");
    axum::serve(listener, app_with_mode(generate, atomic, auth, mode))
        .with_graceful_shutdown(shutdown)
        .await
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = signal::ctrl_c().await {
            tracing::warn!(target: LOG_TARGET, %error, "failed to install Ctrl+C handler");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match signal::unix::signal(signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(error) => {
                tracing::warn!(target: LOG_TARGET, %error, "failed to install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!(target: LOG_TARGET, "received Ctrl+C, shutting down"),
        _ = terminate => tracing::info!(target: LOG_TARGET, "received SIGTERM, shutting down"),
    }
}
