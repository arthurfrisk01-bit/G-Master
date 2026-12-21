use tokio::net::TcpListener;

use gm_market::{router, AppState, Config};

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("gm-market 启动失败：{error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let config = Config::from_env()?;
    let bind = config.bind;
    let data_dir = config.data_dir.clone();
    let state = AppState::new(config)?;
    let listener = TcpListener::bind(bind)
        .await
        .map_err(|error| format!("无法监听 {bind}: {error}"))?;
    eprintln!(
        "[gm-market] listening on {bind}, data dir {}",
        data_dir.display()
    );
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|error| format!("服务异常退出：{error}"))
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = match signal(SignalKind::terminate()) {
            Ok(signal) => signal,
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                return;
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
