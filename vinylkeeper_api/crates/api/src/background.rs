//! Tasks started once the request is done, as FastAPI's BackgroundTasks: the member never waits
//! on Discogs. They log their own failures.

use crate::state::AppState;

/// The Discogs metadata of an album just added, if it still waits for it
pub fn enrich_album(state: &AppState, external_album_id: String) {
    let enrichment = state.enrichment.clone();
    tokio::spawn(async move { enrichment.enrich_added_album(&external_album_id).await });
}

/// The queue of prices to ask again, under the price lock of the whole server
pub fn price_requests(state: &AppState) {
    let prices = state.prices.clone();
    tokio::spawn(async move { prices.run_requests().await });
}

/// The queued Discogs imports, one after the other under the import lock of the whole server
pub fn discogs_imports(state: &AppState) {
    let imports = state.discogs_imports.clone();
    tokio::spawn(async move { imports.run_queued().await });
}
