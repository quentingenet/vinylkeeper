//! What the handlers share, built once at startup

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use vinylkeeper_application::account::AccountService;
use vinylkeeper_application::atlas::AtlasService;
use vinylkeeper_application::auth::AuthService;
use vinylkeeper_application::blocks::BlockService;
use vinylkeeper_application::collection_edits::CollectionEditService;
use vinylkeeper_application::collection_reports::CollectionReportService;
use vinylkeeper_application::collections::CollectionService;
use vinylkeeper_application::credentials::CredentialsService;
use vinylkeeper_application::dashboard::DashboardService;
use vinylkeeper_application::discogs_import::DiscogsImportService;
use vinylkeeper_application::discogs_oauth::DiscogsOAuthService;
use vinylkeeper_application::discogs_usage::{DiscogsUsageService, UsageRecorder};
use vinylkeeper_application::enrichment::EnrichmentService;
use vinylkeeper_application::exports::ExportService;
use vinylkeeper_application::external_references::ExternalReferenceService;
use vinylkeeper_application::images::CoverService;
use vinylkeeper_application::login::LoginService;
use vinylkeeper_application::member_admin::MemberAdminService;
use vinylkeeper_application::moderation::ModerationService;
use vinylkeeper_application::music_search::MusicSearchService;
use vinylkeeper_application::place_reports::PlaceReportService;
use vinylkeeper_application::prices::PriceService;
use vinylkeeper_application::session::SessionService;
use vinylkeeper_application::shared::SharedCollectionService;
use vinylkeeper_application::signup::SignupService;
use vinylkeeper_application::spinning_now::SpinningNowService;
use vinylkeeper_application::spots::SpotService;
use vinylkeeper_application::wishlist::WishlistService;
use vinylkeeper_domain::discogs_usage::DiscogsSource;
use vinylkeeper_infrastructure::atlas::PgAtlasRepository;
use vinylkeeper_infrastructure::blocks::PgBlockRepository;
use vinylkeeper_infrastructure::collection_edits::PgCollectionEditRepository;
use vinylkeeper_infrastructure::collection_reports::PgCollectionReportRepository;
use vinylkeeper_infrastructure::collections::PgCollectionRepository;
use vinylkeeper_infrastructure::dashboard::PgDashboardRepository;
use vinylkeeper_infrastructure::discogs::{DiscogsClient, DiscogsHttp};
use vinylkeeper_infrastructure::discogs_import::PgDiscogsImportRepository;
use vinylkeeper_infrastructure::discogs_oauth::{
    DiscogsOAuthHttp, FernetCipher, PgDiscogsConnectionRepository,
};
use vinylkeeper_infrastructure::discogs_usage::PgDiscogsUsageRepository;
use vinylkeeper_infrastructure::dns::DnsMailDomains;
use vinylkeeper_infrastructure::enrichment::PgEnrichmentRepository;
use vinylkeeper_infrastructure::exchange_rates::FrankfurterRates;
use vinylkeeper_infrastructure::exports::PgExportRepository;
use vinylkeeper_infrastructure::external_references::PgExternalReferenceRepository;
use vinylkeeper_infrastructure::geocoding::NominatimGeocoder;
use vinylkeeper_infrastructure::images::{DiskCoverCache, HttpCoverSource, ImageCoverCodec};
use vinylkeeper_infrastructure::jwt::JwtKeys;
use vinylkeeper_infrastructure::mail::SmtpMailer;
use vinylkeeper_infrastructure::members::PgMemberRepository;
use vinylkeeper_infrastructure::moderation::PgModerationRepository;
use vinylkeeper_infrastructure::passwords::Argon2Passwords;
use vinylkeeper_infrastructure::place_reports::PgPlaceReportRepository;
use vinylkeeper_infrastructure::prices::PgPriceRepository;
use vinylkeeper_infrastructure::sessions::PgSessionRepository;
use vinylkeeper_infrastructure::spinning_now::PgSpinningNowRepository;
use vinylkeeper_infrastructure::wishlist::PgWishlistRepository;

use crate::config::{CookieSettings, Settings};

pub type Signup = SignupService<PgMemberRepository, Argon2Passwords, JwtKeys, SmtpMailer>;
pub type Credentials = CredentialsService<PgMemberRepository, Argon2Passwords, JwtKeys, SmtpMailer>;
pub type Spots = SpotService<PgAtlasRepository, NominatimGeocoder, SmtpMailer>;
pub type Moderation = ModerationService<PgModerationRepository, SmtpMailer>;
pub type DiscogsOAuth =
    DiscogsOAuthService<PgDiscogsConnectionRepository, DiscogsOAuthHttp, FernetCipher>;
pub type DiscogsImports =
    DiscogsImportService<PgDiscogsImportRepository, DiscogsHttp, DiscogsOAuth>;
pub type Covers = CoverService<HttpCoverSource, ImageCoverCodec, DiskCoverCache>;
pub type PlaceReports =
    PlaceReportService<PgPlaceReportRepository, PgAtlasRepository, NominatimGeocoder, SmtpMailer>;

/// The ways out of the process. Building them opens no connection: the pool connects lazily, the
/// mailer at each mail, the resolver and the geocoder at each lookup.
pub struct Adapters {
    pub pool: PgPool,
    pub keys: JwtKeys,
    pub mailer: SmtpMailer,
    pub domains: DnsMailDomains,
    pub geocoder: NominatimGeocoder,
    /// The calls to Discogs this process counts, written by a task of main about once a minute
    pub discogs_usage: Arc<UsageRecorder>,
    /// The HTTP client of Discogs, counting its calls in discogs_usage
    pub discogs: DiscogsHttp,
    pub exchange_rates: FrankfurterRates,
    /// The Discogs CDN, for the cover proxy
    pub cover_source: HttpCoverSource,
}

impl Adapters {
    /// A missing key, a broken mail setting or an unreadable resolv.conf stops the API at once
    pub fn from_settings(settings: &Settings) -> Result<Self, Box<dyn std::error::Error>> {
        let discogs_usage = Arc::new(UsageRecorder::default());
        Ok(Self {
            discogs: DiscogsHttp::new(settings.discogs.clone(), discogs_usage.clone())?,
            exchange_rates: FrankfurterRates::new(&settings.exchange_rates_url)?,
            cover_source: HttpCoverSource::new(&settings.discogs.user_agent)?,
            discogs_usage,
            pool: vinylkeeper_infrastructure::db::pool(&settings.db)?,
            keys: JwtKeys::from_dir(&settings.jwt_keys_dir, settings.tokens)?,
            mailer: SmtpMailer::new(&settings.mail)?,
            domains: DnsMailDomains::from_system()?,
            geocoder: NominatimGeocoder::new(
                &settings.nominatim_url,
                &settings.discogs.user_agent,
            )?,
        })
    }
}

#[derive(Clone)]
pub struct AppState {
    pub atlas: Arc<AtlasService<PgAtlasRepository>>,
    pub auth: Arc<AuthService<JwtKeys, PgMemberRepository>>,
    pub account: Arc<AccountService<PgMemberRepository>>,
    pub login: Arc<LoginService<PgMemberRepository, Argon2Passwords>>,
    pub sessions: Arc<SessionService<PgSessionRepository, JwtKeys, PgMemberRepository>>,
    pub signup: Arc<Signup>,
    pub credentials: Arc<Credentials>,
    pub spots: Arc<Spots>,
    pub moderation: Arc<Moderation>,
    pub place_reports: Arc<PlaceReports>,
    pub collections: Arc<CollectionService<PgCollectionRepository>>,
    pub blocks: Arc<BlockService<PgBlockRepository>>,
    pub member_admin: Arc<MemberAdminService<PgMemberRepository>>,
    pub collection_edits: Arc<CollectionEditService<PgCollectionEditRepository>>,
    pub shared: Arc<SharedCollectionService<PgCollectionRepository, PgWishlistRepository>>,
    pub wishlist: Arc<WishlistService<PgWishlistRepository>>,
    pub external_references: Arc<ExternalReferenceService<PgExternalReferenceRepository>>,
    pub exports: Arc<ExportService<PgExportRepository>>,
    pub spinning_now: Arc<SpinningNowService<PgSpinningNowRepository>>,
    pub dashboard: Arc<DashboardService<PgDashboardRepository, PgSpinningNowRepository>>,
    pub discogs_usage: Arc<DiscogsUsageService<PgDiscogsUsageRepository>>,
    pub music_search: Arc<MusicSearchService<DiscogsClient>>,
    pub enrichment: Arc<EnrichmentService<PgEnrichmentRepository, DiscogsHttp>>,
    pub prices: Arc<PriceService<PgPriceRepository, DiscogsHttp, FrankfurterRates>>,
    pub collection_reports: Arc<CollectionReportService<PgCollectionReportRepository, SmtpMailer>>,
    pub covers: Arc<Covers>,
    pub discogs_oauth: Arc<DiscogsOAuth>,
    pub discogs_imports: Arc<DiscogsImports>,
    /// FRONTEND_URL, where the Discogs callback sends the member back
    pub frontend_url: Arc<str>,
    /// IMAGE_CACHE_LIFETIME_SECONDS, also the max-age of the covers sent
    pub cover_lifetime_seconds: u32,
    /// The DNS check of new email addresses, part of the validation of a request
    pub mail_domains: DnsMailDomains,
    /// Signs the access tokens
    pub keys: Arc<JwtKeys>,
    pub cookies: Arc<CookieSettings>,
    pub csrf_enforce: bool,
}

impl AppState {
    pub fn new(settings: &Settings, adapters: Adapters) -> Self {
        let Adapters {
            pool,
            keys,
            mailer,
            domains,
            geocoder,
            discogs_usage: _,
            discogs,
            exchange_rates,
            cover_source,
        } = adapters;
        let members = PgMemberRepository::new(pool.clone());
        let discogs_oauth = Arc::new(DiscogsOAuthService::new(
            PgDiscogsConnectionRepository::new(pool.clone()),
            DiscogsOAuthHttp::new(discogs.clone()),
            FernetCipher::from_key(&settings.discogs_token_key),
            settings.discogs_oauth.clone(),
        ));
        let sessions = PgSessionRepository::new(pool.clone());
        let admin_email = (!settings.is_development()).then(|| settings.mail.admin_email.clone());
        Self {
            atlas: Arc::new(AtlasService::new(PgAtlasRepository::new(pool.clone()))),
            moderation: Arc::new(ModerationService::new(
                PgModerationRepository::new(pool.clone()),
                mailer.clone(),
            )),
            blocks: Arc::new(BlockService::new(PgBlockRepository::new(pool.clone()))),
            member_admin: Arc::new(MemberAdminService::new(PgMemberRepository::new(
                pool.clone(),
            ))),
            collections: Arc::new(CollectionService::new(PgCollectionRepository::new(
                pool.clone(),
            ))),
            collection_edits: Arc::new(CollectionEditService::new(
                PgCollectionEditRepository::new(pool.clone()),
            )),
            shared: Arc::new(SharedCollectionService::new(
                PgCollectionRepository::new(pool.clone()),
                PgWishlistRepository::new(pool.clone()),
            )),
            wishlist: Arc::new(WishlistService::new(PgWishlistRepository::new(
                pool.clone(),
            ))),
            external_references: Arc::new(ExternalReferenceService::new(
                PgExternalReferenceRepository::new(pool.clone()),
            )),
            exports: Arc::new(ExportService::new(PgExportRepository::new(pool.clone()))),
            spinning_now: Arc::new(SpinningNowService::new(PgSpinningNowRepository::new(
                pool.clone(),
            ))),
            discogs_usage: Arc::new(DiscogsUsageService::new(PgDiscogsUsageRepository::new(
                pool.clone(),
            ))),
            enrichment: Arc::new(EnrichmentService::new(
                PgEnrichmentRepository::new(pool.clone()),
                discogs.clone(),
                settings.album_enrichment_enabled,
            )),
            prices: Arc::new(PriceService::new(
                PgPriceRepository::new(pool.clone()),
                discogs.clone(),
                exchange_rates,
            )),
            discogs_imports: Arc::new(DiscogsImportService::new(
                PgDiscogsImportRepository::new(pool.clone()),
                discogs.clone(),
                discogs_oauth.clone(),
            )),
            discogs_oauth,
            frontend_url: Arc::from(settings.mail.frontend_url.as_str()),
            covers: Arc::new(CoverService::new(
                cover_source,
                ImageCoverCodec,
                DiskCoverCache::new(
                    settings.covers.cache_dir.clone(),
                    Duration::from_secs(settings.covers.lifetime_seconds.into()),
                ),
            )),
            cover_lifetime_seconds: settings.covers.lifetime_seconds,
            music_search: Arc::new(MusicSearchService::new(
                discogs.client(DiscogsSource::Search),
                discogs.client(DiscogsSource::Metadata),
            )),
            dashboard: Arc::new(DashboardService::new(
                PgDashboardRepository::new(pool.clone()),
                PgSpinningNowRepository::new(pool.clone()),
                settings.prices,
            )),
            collection_reports: Arc::new(CollectionReportService::new(
                PgCollectionReportRepository::new(pool.clone()),
                mailer.clone(),
                settings.mail.admin_email.clone(),
            )),
            place_reports: Arc::new(PlaceReportService::new(
                PgPlaceReportRepository::new(pool.clone()),
                PgAtlasRepository::new(pool.clone()),
                geocoder.clone(),
                mailer.clone(),
                settings.mail.admin_email.clone(),
            )),
            spots: Arc::new(SpotService::new(
                PgAtlasRepository::new(pool.clone()),
                geocoder,
                mailer.clone(),
                settings.mail.admin_email.clone(),
            )),
            auth: Arc::new(AuthService::new(keys.clone(), members.clone())),
            account: Arc::new(AccountService::new(members.clone())),
            login: Arc::new(LoginService::new(members.clone(), Argon2Passwords::new())),
            signup: Arc::new(SignupService::new(
                members.clone(),
                Argon2Passwords::new(),
                keys.clone(),
                mailer.clone(),
                admin_email,
            )),
            credentials: Arc::new(CredentialsService::new(
                members.clone(),
                Argon2Passwords::new(),
                keys.clone(),
                mailer,
                settings.mail.admin_email.clone(),
            )),
            sessions: Arc::new(SessionService::new(sessions, keys.clone(), members)),
            mail_domains: domains,
            keys: Arc::new(keys),
            cookies: Arc::new(settings.cookies.clone()),
            csrf_enforce: settings.csrf_enforce,
        }
    }
}
