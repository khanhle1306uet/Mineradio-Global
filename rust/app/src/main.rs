use mineradio_app::{ServerConfig, start_embedded_server};

#[tokio::main]
async fn main() {
    let config = ServerConfig::from_env();
    let server = match start_embedded_server(config).await {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Mineradio server failed to start: {err}");
            std::process::exit(1);
        }
    };
    println!("======================================================");
    println!(" Mineradio Server (Rust)  ->  {}", server.base_url());
    println!("======================================================");
    server.run_until(shutdown_signal()).await;
}

/// Ctrl-C or SIGTERM: stop taking requests and finish the open ones.
pub async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("a SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
