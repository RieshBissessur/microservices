//! Binary entry point for the messenger-service.

#[tokio::main]
// Startup failures are reported here, before tracing is necessarily initialised.
#[allow(clippy::print_stderr)]
async fn main() {
    if let Err(err) = messenger_service::run().await {
        eprintln!("messenger-service failed to start: {err}");
        std::process::exit(1);
    }
}
