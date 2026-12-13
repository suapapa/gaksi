//! Local gRPC server exposing the same avatar controls as the REST API.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::sync::oneshot;

use crate::api::ApiContext;
use crate::error::CoreError;

/// Running tonic gRPC server hosted on a dedicated Tokio runtime.
pub struct GrpcServer {
    pub local_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl GrpcServer {
    /// Starts the localhost gRPC API server on `bind_addr`.
    pub fn start(bind_addr: SocketAddr, ctx: ApiContext) -> Result<Self, CoreError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("ravartar-grpc")
            .enable_all()
            .build()
            .map_err(CoreError::RuntimeInit)?;

        let listener = runtime
            .block_on(tokio::net::TcpListener::bind(bind_addr))
            .map_err(|source| CoreError::ApiBind {
                addr: bind_addr,
                source,
            })?;
        let local_addr = listener.local_addr().map_err(|source| CoreError::ApiBind {
            addr: bind_addr,
            source,
        })?;

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let service = service::RavatarGrpc::new(ctx);

        runtime.spawn(async move {
            let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
            let server = tonic::transport::Server::builder()
                .add_service(service.into_server())
                .serve_with_incoming_shutdown(incoming, async {
                    let _ = shutdown_rx.await;
                });
            if let Err(err) = server.await {
                tracing::error!(error = %err, "tonic gRPC server exited with error");
            }
        });

        Ok(Self {
            local_addr,
            shutdown_tx: Some(shutdown_tx),
            runtime: Some(runtime),
        })
    }

    /// Gracefully stops the server and joins its runtime.
    pub fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_timeout(Duration::from_secs(2));
        }
    }
}

impl Drop for GrpcServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_timeout(Duration::from_secs(1));
        }
    }
}

pub mod proto {
    #![allow(clippy::all, clippy::pedantic, missing_docs)]
    tonic::include_proto!("ravartar.v1");
}

mod service;
