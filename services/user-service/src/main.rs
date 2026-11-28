//! Binary entry point for the user-service.

#[tokio::main]
// Startup failures are reported here, before tracing is necessarily initialised.
#[allow(clippy::print_stderr)]
async fn main() {
    if let Err(err) = user_service::run().await {
        eprintln!("user-service failed to start: {err}");
        std::process::exit(1);
    }
}
