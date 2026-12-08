//! Writes the calls to Discogs this process counts about once a minute (admin gauge), then once
//! more when stopped, for the server and the command line jobs alike

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use vinylkeeper_application::discogs_usage::{DiscogsUsageService, UsageRecorder};
use vinylkeeper_domain::discogs_usage::FLUSH_INTERVAL_SECONDS;
use vinylkeeper_infrastructure::discogs_usage::PgDiscogsUsageRepository;

pub type Usage = DiscogsUsageService<PgDiscogsUsageRepository>;

pub struct UsageWriter {
    usage: Arc<Usage>,
    recorder: Arc<UsageRecorder>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl UsageWriter {
    pub fn start(usage: Arc<Usage>, recorder: Arc<UsageRecorder>) -> Self {
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn({
            let (usage, recorder) = (usage.clone(), recorder.clone());
            async move {
                let period = Duration::from_secs(FLUSH_INTERVAL_SECONDS.unsigned_abs());
                let mut every =
                    tokio::time::interval_at(tokio::time::Instant::now() + period, period);
                tokio::pin!(stopped);
                // Stopped between two writes only: a write in progress is never cut
                loop {
                    tokio::select! {
                        _ = every.tick() => usage.flush(&recorder).await,
                        _ = &mut stopped => break,
                    }
                }
            }
        });
        Self {
            usage,
            recorder,
            stop,
            task,
        }
    }

    /// Writes the counts not written yet, before the database goes
    pub async fn stop(self) {
        let _ = self.stop.send(());
        if let Err(error) = self.task.await {
            tracing::error!("The Discogs usage writer failed: {error}");
        }
        self.usage.flush(&self.recorder).await;
    }
}
