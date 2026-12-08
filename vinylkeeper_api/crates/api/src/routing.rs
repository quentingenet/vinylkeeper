//! Table of the paths served by the API. axum cannot tell whether a path exists with another
//! method, or whether the same path with or without a trailing slash exists. Both are needed to
//! refuse HEAD and to redirect `/health/` to `/health` like Starlette.
//!
//! `ApiRouter` adds each route to the axum router and to this table at the same time, so they
//! always agree.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Router;
use axum::routing::MethodRouter;

pub struct ApiRouter<S = ()> {
    router: Router<S>,
    patterns: HashSet<&'static str>,
    paths: matchit::Router<()>,
}

impl<S> ApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    pub fn new() -> Self {
        Self {
            router: Router::new(),
            patterns: HashSet::new(),
            paths: matchit::Router::new(),
        }
    }

    /// Same as `Router::route`. A path can be given again with other methods.
    ///
    /// # Panics
    ///
    /// If matchit refuses the path (malformed or in conflict with another). axum panics in the
    /// same case. Routes are fixed in the code, so this shows up at startup and in the tests.
    #[must_use]
    pub fn route(mut self, path: &'static str, method_router: MethodRouter<S>) -> Self {
        if self.patterns.insert(path)
            && let Err(error) = self.paths.insert(path, ())
        {
            panic!("Cannot route {path}: {error}");
        }
        self.router = self.router.route(path, method_router);
        self
    }

    pub fn into_parts(self) -> (Router<S>, KnownPaths) {
        (self.router, KnownPaths(Arc::new(self.paths)))
    }
}

impl<S> Default for ApiRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct KnownPaths(Arc<matchit::Router<()>>);

impl KnownPaths {
    /// True if a route has this decoded path, whatever its method
    pub fn contains(&self, path: &str) -> bool {
        self.0.at(path).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use axum::routing::{get, post};

    use super::*;

    async fn ok() {}

    fn paths() -> KnownPaths {
        let router: ApiRouter = ApiRouter::new()
            .route("/health", get(ok))
            .route("/api/collections/", get(ok))
            .route("/api/collections/", post(ok))
            .route("/api/collections/{collection_id}/details", get(ok));
        router.into_parts().1
    }

    #[test]
    fn knows_static_and_parameterised_paths() {
        let paths = paths();
        assert!(paths.contains("/health"));
        assert!(paths.contains("/api/collections/"));
        assert!(paths.contains("/api/collections/42/details"));
    }

    #[test]
    fn a_slash_makes_another_path() {
        let paths = paths();
        assert!(!paths.contains("/health/"));
        assert!(!paths.contains("/api/collections"));
        assert!(!paths.contains(""));
    }
}
