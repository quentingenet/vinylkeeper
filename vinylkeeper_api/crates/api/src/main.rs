use std::process::ExitCode;
use std::sync::Arc;

use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
use vinylkeeper_api::config::Settings;
use vinylkeeper_api::jobs::{self, Command};
use vinylkeeper_api::logging::PythonFormat;
use vinylkeeper_api::migrate::Start;
use vinylkeeper_api::state::Adapters;
use vinylkeeper_api::usage_writer::UsageWriter;
use vinylkeeper_application::discogs_usage::DiscogsUsageService;
use vinylkeeper_infrastructure::discogs_usage::PgDiscogsUsageRepository;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match jobs::parse(&args) {
        Ok(Command::Help) => {
            println!("{}", jobs::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(command) => command,
        Err(reason) => {
            eprintln!("{reason}\n\n{}", jobs::USAGE);
            return ExitCode::from(2);
        }
    };
    // The levels of app/core/logging.py: INFO for the API, ERROR for the libraries. RUST_LOG
    // replaces them. The console only: the log viewer reads it, the Python log files were never kept.
    tracing_subscriber::fmt()
        .event_format(PythonFormat)
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            EnvFilter::new(
                "error,vinylkeeper_api=info,vinylkeeper_application=info,\
                 vinylkeeper_infrastructure=info,vinylkeeper_domain=info",
            )
        }))
        .init();

    if command == Command::Migrate {
        return migrate().await;
    }
    let outcome = match Settings::from_env() {
        Err(error) => Err(error.into()),
        Ok(settings) => match &command {
            Command::EnrichAlbums(args) => jobs::enrich_albums(&settings, args).await,
            Command::RefreshRates => jobs::refresh_rates(&settings).await,
            Command::Serve | Command::Help | Command::Migrate => serve(&settings).await,
        },
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if command == Command::Serve => {
            tracing::error!("The API stopped: {error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            tracing::error!("The job failed: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The schema migrations, with DATABASE_URL only
async fn migrate() -> ExitCode {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        tracing::error!("The migrations need DATABASE_URL");
        return ExitCode::FAILURE;
    };
    match vinylkeeper_api::migrate::run(&url).await {
        Ok(start) => {
            match start {
                Start::FromAlembic => tracing::info!(
                    "Alembic database at {}: baseline recorded as applied",
                    vinylkeeper_api::migrate::ALEMBIC_HEAD
                ),
                Start::Empty => tracing::info!("Empty database: schema created"),
                Start::Tracked => {}
            }
            tracing::info!("Migrations up to date");
            ExitCode::SUCCESS
        }
        Err(error) => {
            tracing::error!("The migrations failed: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(settings: &Settings) -> Result<(), Box<dyn std::error::Error>> {
    let adapters = Adapters::from_settings(settings)?;
    let pool = adapters.pool.clone();
    // The calls to Discogs this process counts are written about once a minute (admin gauge)
    let recorder = adapters.discogs_usage.clone();
    let usage = Arc::new(DiscogsUsageService::new(PgDiscogsUsageRepository::new(
        pool.clone(),
    )));
    let writer = UsageWriter::start(usage, recorder);
    let listener = TcpListener::bind(settings.bind_addr).await?;
    tracing::info!(
        "VinylKeeper API listening on {} ({})",
        settings.bind_addr,
        settings.app_env
    );
    axum::serve(listener, vinylkeeper_api::app(settings, adapters))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    // The counts not written yet are, before the database goes
    writer.stop().await;
    tracing::info!("✅ HTTP client closed successfully.");
    pool.close().await;
    tracing::info!("✅ Database engine disposed successfully.");
    Ok(())
}

/// Ctrl+C locally or SIGTERM from `docker compose stop`. Requests in progress finish first.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!("Cannot listen for Ctrl+C: {error}");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!("Cannot listen for SIGTERM: {error}");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("Shutting down");
}
