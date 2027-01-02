//! HTTP layer of the VinylKeeper API. `app()` builds the whole router, so the tests run exactly
//! what the server serves.

mod background;
mod body;
pub mod config;
mod cookies;
mod cors;
pub mod error;
mod export;
mod fields;
pub mod jobs;
mod json;
mod lax;
pub mod logging;
pub mod migrate;
mod path;
mod query;
mod reference;
mod routes;
mod routing;
mod session;
mod slash;
pub mod state;
pub mod usage_writer;

use std::sync::Arc;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{Method, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};

use crate::config::Settings;
use crate::cors::CorsPolicy;
use crate::error::ApiError;
use crate::routing::{ApiRouter, KnownPaths};
use crate::state::{Adapters, AppState};

/// NGINX refuses bodies over 10 MB and FastAPI has no limit. With axum's default of 2 MiB, bodies
/// FastAPI accepts would get a 413.
const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

/// Building the app connects to nothing: see Adapters
/// FastAPI tries its routes in order: a method that /update/{collection_id} or
/// /area/{collection_id} lacks reaches /{collection_id}/..., which refuses the word as an id
/// after the session check. matchit prefers the static word, so its routes are given again
/// under it, with the method of the word itself.
macro_rules! word_routes {
    ($router:expr, $word:literal, $own:expr) => {
        $router
            .route(
                concat!("/api/collections/", $word, "/details"),
                $own.get(routes::collections::details),
            )
            .route(
                concat!("/api/collections/", $word, "/records"),
                $own.get(routes::collections::records),
            )
            .route(
                concat!("/api/collections/", $word, "/artists"),
                $own.get(routes::collections::artists),
            )
            .route(
                concat!("/api/collections/", $word, "/search"),
                $own.get(routes::collections::search),
            )
            .route(
                concat!("/api/collections/", $word, "/like"),
                $own.post(routes::collections::like)
                    .delete(routes::collections::unlike),
            )
            .route(
                concat!("/api/collections/", $word, "/reports"),
                $own.post(routes::reports::report_collection),
            )
            .route(
                concat!("/api/collections/", $word, "/save-copy"),
                $own.post(routes::collection_edits::save_copy),
            )
    };
}

pub fn app(settings: &Settings, adapters: Adapters) -> Router {
    let router = ApiRouter::new()
        .route("/", get(routes::root::welcome))
        .route("/health", get(routes::root::health))
        // PATCH on the fixed paths: FastAPI matches them to /{place_id}, and refuses the id
        .route(
            "/api/atlas/map",
            get(routes::atlas::map_places).patch(routes::spots::update_place),
        )
        .route(
            "/api/atlas/by-location",
            get(routes::atlas::places_by_location).patch(routes::spots::update_place),
        )
        .route(
            "/api/atlas/place-types",
            get(routes::atlas::place_types).patch(routes::spots::update_place),
        )
        .route("/api/atlas/", post(routes::spots::create_place))
        .route("/api/atlas/{place_id}", patch(routes::spots::update_place))
        .route(
            "/api/atlas/{place_id}/like",
            post(routes::atlas::like_place).delete(routes::atlas::unlike_place),
        )
        .route(
            "/api/vk-admin/moderation-requests",
            get(routes::moderation::all_requests),
        )
        .route(
            "/api/vk-admin/moderation-requests/pending",
            get(routes::moderation::pending_requests),
        )
        .route(
            "/api/vk-admin/moderation-requests/{request_id}",
            get(routes::moderation::request),
        )
        .route(
            "/api/vk-admin/moderation-requests/{request_id}/approve",
            post(routes::moderation::approve),
        )
        .route(
            "/api/vk-admin/moderation-requests/{request_id}/reject",
            post(routes::moderation::reject),
        )
        .route(
            "/api/vk-admin/moderation-stats",
            get(routes::moderation::stats),
        )
        .route(
            "/api/atlas/{place_id}/reports",
            post(routes::reports::report_place),
        )
        .route(
            "/api/vk-admin/place-reports",
            get(routes::reports::place_reports),
        )
        .route(
            "/api/vk-admin/place-reports/{report_id}/resolve",
            post(routes::reports::resolve_place_report),
        )
        .route(
            "/api/vk-admin/place-reports/{report_id}/dismiss",
            post(routes::reports::dismiss_place_report),
        )
        .route(
            "/api/collections/",
            get(routes::collections::member_collections),
        )
        // DELETE on the fixed words: FastAPI reaches /{collection_id} and refuses the id
        .route(
            "/api/collections/add",
            post(routes::collection_edits::create).delete(routes::collection_edits::delete),
        )
        .route(
            "/api/collections/update/{collection_id}",
            patch(routes::collection_edits::update),
        )
        .route(
            "/api/collections/area/{collection_id}",
            patch(routes::collection_edits::switch_area),
        );
    let router = word_routes!(router, "update", patch(routes::collection_edits::update));
    let router = word_routes!(router, "area", patch(routes::collection_edits::switch_area));
    let (routes, paths) = router
        .route(
            "/api/collections/public",
            get(routes::collections::public_collections).delete(routes::collection_edits::delete),
        )
        .route(
            "/api/collections/shared/{share_token}",
            get(routes::shared::summary),
        )
        // Other methods on a word after shared: FastAPI tries the routes in order and reaches
        // /{collection_id}/..., which refuses the id "shared"
        .route(
            "/api/collections/shared/like",
            get(routes::shared::summary)
                .post(routes::collections::like)
                .delete(routes::collections::unlike),
        )
        .route(
            "/api/collections/shared/save-copy",
            get(routes::shared::summary).post(routes::collection_edits::save_copy),
        )
        .route(
            "/api/collections/shared/reports",
            get(routes::shared::summary).post(routes::reports::report_collection),
        )
        .route(
            "/api/collections/shared/{share_token}/{kind}",
            get(routes::shared::items),
        )
        .route(
            "/api/collections/{collection_id}/details",
            get(routes::collections::details),
        )
        .route(
            "/api/collections/{collection_id}/records",
            get(routes::collections::records),
        )
        .route(
            "/api/collections/{collection_id}/artists",
            get(routes::collections::artists),
        )
        .route(
            "/api/collections/{collection_id}/search",
            get(routes::collections::search),
        )
        .route(
            "/api/collections/{collection_id}/export/albums.csv",
            get(routes::exports::collection_albums_csv),
        )
        .route(
            "/api/collections/{collection_id}/export/artists.csv",
            get(routes::exports::collection_artists_csv),
        )
        .route(
            "/api/collections/{collection_id}/export/albums.ods",
            get(routes::exports::collection_albums_ods),
        )
        .route(
            "/api/collections/{collection_id}/export/artists.ods",
            get(routes::exports::collection_artists_ods),
        )
        .route(
            "/api/collections/{collection_id}/like",
            post(routes::collections::like).delete(routes::collections::unlike),
        )
        .route(
            "/api/collections/{collection_id}",
            delete(routes::collection_edits::delete),
        )
        .route(
            "/api/collections/{collection_id}/save-copy",
            post(routes::collection_edits::save_copy),
        )
        .route(
            "/api/collections/{collection_id}/albums/{album_id}",
            delete(routes::collection_edits::remove_album),
        )
        .route(
            "/api/collections/{collection_id}/artists/{artist_id}",
            delete(routes::collection_edits::remove_artist),
        )
        .route(
            "/api/collections/{collection_id}/albums/{album_id}/copies",
            post(routes::collection_copies::add_copy),
        )
        .route(
            "/api/collections/{collection_id}/albums/{album_id}/copies/{copy_id}",
            patch(routes::collection_copies::update_copy)
                .delete(routes::collection_copies::delete_copy),
        )
        .route(
            "/api/collections/{collection_id}/albums/{album_id}/pressing/confirm",
            post(routes::collection_copies::confirm_pressing),
        )
        .route(
            "/api/collections/shared/albums/{album_id}",
            get(routes::shared::items).delete(routes::collection_edits::remove_album),
        )
        .route(
            "/api/collections/shared/artists/{artist_id}",
            get(routes::shared::items).delete(routes::collection_edits::remove_artist),
        )
        .route(
            "/api/collections/{collection_id}/reports",
            post(routes::reports::report_collection),
        )
        .route(
            "/api/vk-admin/collection-reports",
            get(routes::reports::collection_reports),
        )
        .route(
            "/api/vk-admin/collection-reports/{report_id}/resolve",
            post(routes::reports::resolve_collection_report),
        )
        .route(
            "/api/vk-admin/collection-reports/{report_id}/dismiss",
            post(routes::reports::dismiss_collection_report),
        )
        .route(
            "/api/vk-admin/collection-reports/{report_id}/make-private",
            post(routes::reports::make_reported_collection_private),
        )
        .route(
            "/api/vk-admin/places/{place_id}",
            patch(routes::reports::correct_place).delete(routes::reports::remove_place),
        )
        .route("/api/users/auth", post(routes::auth::login))
        .route("/api/users/refresh-token", post(routes::auth::refresh))
        .route("/api/users/logout", post(routes::auth::logout))
        .route("/api/users/register", post(routes::signup::register))
        .route(
            "/api/users/confirm-email",
            post(routes::signup::confirm_email),
        )
        .route(
            "/api/users/me/confirm-email/resend",
            post(routes::signup::resend_confirmation),
        )
        .route(
            "/api/users/me",
            get(routes::users::me).delete(routes::account::delete_account),
        )
        .route(
            "/api/users/forgot-password",
            post(routes::account::forgot_password),
        )
        .route(
            "/api/users/reset-password/check",
            post(routes::account::check_reset_token),
        )
        .route(
            "/api/users/reset-password",
            post(routes::account::reset_password),
        )
        .route(
            "/api/users/me/password",
            put(routes::account::change_password),
        )
        .route(
            "/api/users/me/email",
            post(routes::account::request_email_change),
        )
        .route("/api/users/contact", post(routes::account::contact))
        .route(
            "/api/external-references/wishlist",
            get(routes::wishlist::wishlist),
        )
        .route(
            "/api/external-references/wishlist/{wishlist_id}",
            get(routes::wishlist::wish).delete(routes::wishlist::remove_wish),
        )
        .route("/api/images/proxy", get(routes::images::proxy))
        .route(
            "/api/discogs-import/connection",
            get(routes::discogs_import::connection).delete(routes::discogs_import::disconnect),
        )
        .route(
            "/api/discogs-import/connect",
            post(routes::discogs_import::connect),
        )
        .route(
            "/api/discogs-import/oauth/complete",
            post(routes::discogs_import::complete),
        )
        .route(
            "/api/discogs-import/oauth/callback",
            get(routes::discogs_import::callback),
        )
        .route(
            "/api/discogs-import/preview",
            get(routes::discogs_import::preview),
        )
        .route("/api/discogs-import/", post(routes::discogs_import::start))
        .route(
            "/api/discogs-import/latest",
            get(routes::discogs_import::latest),
        )
        .route(
            "/api/request-proxy/search-music/page",
            post(routes::request_proxy::search),
        )
        .route(
            "/api/request-proxy/music-metadata/artist/{artist_id}",
            get(routes::request_proxy::artist),
        )
        .route(
            "/api/request-proxy/music-metadata/album/{album_id}",
            get(routes::request_proxy::album),
        )
        .route("/api/spinning-now/", get(routes::spinning_now::pick))
        .route(
            "/api/spinning-now/options",
            get(routes::spinning_now::options),
        )
        .route("/api/dashboard/stats", get(routes::dashboard::stats))
        .route(
            "/api/vk-admin/discogs-usage",
            get(routes::discogs_usage::usage),
        )
        .route("/api/dashboard/value", get(routes::dashboard::value))
        .route(
            "/api/dashboard/value/refresh",
            post(routes::dashboard::refresh_value),
        )
        .route(
            "/api/dashboard/breakdown",
            get(routes::dashboard::breakdown),
        )
        .route(
            "/api/external-references/wishlist/export/csv",
            get(routes::exports::wishlist_csv),
        )
        .route(
            "/api/external-references/wishlist/export/ods",
            get(routes::exports::wishlist_ods),
        )
        .route(
            "/api/external-references/collection/{collection_id}/add",
            post(routes::external_references::add_to_collection),
        )
        .route(
            "/api/external-references/collection/owned",
            get(routes::external_references::owned_pressings),
        )
        .route(
            "/api/external-references/collection/{collection_id}/albums/{album_id}/replace",
            post(routes::external_references::replace_pressing),
        )
        .route(
            "/api/external-references/wishlist/{wishlist_id}/move-to-collection",
            post(routes::external_references::move_to_collection),
        )
        // FastAPI sends the other methods of /wishlist/add to /wishlist/{wishlist_id}, which
        // refuses the word as an id
        .route(
            "/api/external-references/wishlist/add",
            post(routes::wishlist::add_wish)
                .get(routes::wishlist::wish)
                .delete(routes::wishlist::remove_wish),
        )
        .route("/api/users/me/settings", get(routes::users::settings))
        .route("/api/users/me/currency", put(routes::users::set_currency))
        .route("/api/users/me/language", put(routes::users::set_language))
        .route("/api/users/me/blocks", get(routes::blocks::blocked_members))
        .route(
            "/api/users/me/blocks/{user_uuid}",
            post(routes::blocks::block).delete(routes::blocks::unblock),
        )
        .route(
            "/api/vk-admin/user-blocks",
            get(routes::blocks::latest_blocks),
        )
        .route("/api/vk-admin/members", get(routes::members::members))
        .route("/api/vk-admin/top-members", get(routes::members::top))
        .route(
            "/api/vk-admin/members/{user_uuid}",
            delete(routes::members::delete),
        )
        .route(
            "/api/vk-admin/members/{user_uuid}/disable",
            post(routes::members::disable),
        )
        .route(
            "/api/vk-admin/members/{user_uuid}/enable",
            post(routes::members::enable),
        )
        .into_parts();

    let fallback_paths = paths.clone();
    let routes = routes
        .route_layer(middleware::from_fn(logging::remember_route))
        .fallback(move |request: Request| {
            let paths = fallback_paths.clone();
            async move { slash::redirect_or_not_found(&paths, &request) }
        })
        .method_not_allowed_fallback(method_not_allowed)
        .with_state(AppState::new(settings, adapters));

    let cors_policy = Arc::new(CorsPolicy::new(settings.allowed_origins.clone()));
    // The last layer added runs first. On the inner router, `layer` would wrap each route
    // separately, below the code that adds the Allow header. Wrapping the whole inner router in
    // an outer one puts these layers around everything.
    Router::new()
        .fallback_service(routes)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(middleware::from_fn_with_state(paths, refuse_head))
        .layer(middleware::from_fn_with_state(cors_policy, cors::cors))
        .layer(middleware::map_response(drop_allow_header))
        .layer(middleware::from_fn_with_state(
            settings.is_production(),
            logging::log_errors,
        ))
}

async fn method_not_allowed() -> ApiError {
    ApiError::method_not_allowed()
}

/// axum adds an Allow header to its 405 after the fallback has run. FastAPI sends none, and no
/// route of the API sets one, so it is removed here.
async fn drop_allow_header(mut response: Response) -> Response {
    response.headers_mut().remove(header::ALLOW);
    response
}

/// axum serves HEAD on every GET route but FastAPI answers 405. On a path that no route has, HEAD
/// goes to the fallback like any other method (redirect or 404).
async fn refuse_head(State(paths): State<KnownPaths>, request: Request, next: Next) -> Response {
    if request.method() == Method::HEAD && paths.contains(&slash::decoded_path(request.uri())) {
        return ApiError::method_not_allowed().into_response();
    }
    next.run(request).await
}
