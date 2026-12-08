//! The cover proxy (ImageProxyService of app/services/image_proxy_service.py): a Discogs image
//! fetched, resized to a served size, encoded as WebP or JPEG, and kept on disk when asked.

use serde_json::{Map, Value, json};
use vinylkeeper_domain::images::{
    ALLOWED_DOMAINS, ALLOWED_FORMATS, CoverFormat, DimensionRefusal, MAX_DIMENSION, MAX_IMAGE_SIZE,
    SourceRefusal, check_dimensions, normalize_source, snap_quality, snap_size,
};

use crate::error::AppError;

/// The query of `GET /api/images/proxy`, already validated as FastAPI does
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverRequest {
    pub src: String,
    pub width: i64,
    pub height: i64,
    pub quality: i64,
    pub accept_webp: bool,
    pub cacheable: bool,
}

/// A cover ready to send
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub data: Vec<u8>,
    pub format: CoverFormat,
}

/// What names a cover in the cache, once the request is snapped to the served values
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverKey {
    pub src: String,
    pub width: u32,
    pub height: u32,
    pub quality: u8,
    pub format: CoverFormat,
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// Beyond MAX_IMAGE_SIZE, the size announced or read so far in the details
    #[error("image too large")]
    TooLarge { size: Value },
    /// The request failed or the status is not a success, as httpx says it
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    /// Not one of ALLOWED_FORMATS
    #[error("unsupported image format")]
    Unsupported,
    /// The image could not be decoded, resized or encoded
    #[error("{0}")]
    Failed(String),
}

/// Fetches the image at a normalized source URL
pub trait CoverSource: Send + Sync {
    fn fetch(&self, url: &str) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send;
}

/// Decodes an image of an allowed format, resizes it as Pillow's `thumbnail` does and encodes it
pub trait CoverCodec: Send + Sync {
    fn resize(
        &self,
        data: Vec<u8>,
        key: &CoverKey,
    ) -> impl Future<Output = Result<Vec<u8>, CodecError>> + Send;
}

/// The disk cache of the covers. Its errors are the unexpected ones: Python lets an OSError
/// through, a bare 500.
pub trait CoverCache: Send + Sync {
    /// The cover if cached and still fresh
    fn load(
        &self,
        key: &CoverKey,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, std::io::Error>> + Send;
    fn save(
        &self,
        key: &CoverKey,
        data: &[u8],
    ) -> impl Future<Output = Result<(), std::io::Error>> + Send;
}

pub struct CoverService<S, C, K> {
    source: S,
    codec: C,
    cache: K,
}

impl<S: CoverSource, C: CoverCodec, K: CoverCache> CoverService<S, C, K> {
    pub fn new(source: S, codec: C, cache: K) -> Self {
        Self {
            source,
            codec,
            cache,
        }
    }

    pub async fn cover(&self, request: &CoverRequest) -> Result<Cover, AppError> {
        let src =
            normalize_source(&request.src).map_err(|refusal| source_error(refusal, request))?;
        check_dimensions(request.width, request.height)
            .map_err(|refusal| dimension_error(refusal, request))?;
        if !(1..=100).contains(&request.quality) {
            return Err(invalid(
                "Quality must be between 1 and 100".to_owned(),
                [("quality", json!(request.quality))],
            ));
        }
        let key = CoverKey {
            src,
            width: snap_size(request.width),
            height: snap_size(request.height),
            quality: snap_quality(request.quality),
            format: CoverFormat::for_accept(request.accept_webp),
        };
        if request.cacheable
            && let Some(data) = self.cache.load(&key).await.map_err(AppError::unexpected)?
        {
            return Ok(Cover {
                data,
                format: key.format,
            });
        }
        let image = self
            .source
            .fetch(&key.src)
            .await
            .map_err(|error| match error {
                FetchError::TooLarge { size } => invalid(
                    format!("Image size exceeds maximum allowed ({MAX_IMAGE_SIZE} bytes)"),
                    [("size", size)],
                ),
                FetchError::Failed(reason) => {
                    tracing::error!("Failed to fetch image from {}: {reason}", key.src);
                    AppError::ExternalService {
                        message: "Failed to fetch image".to_owned(),
                        details: Map::new(),
                    }
                }
            })?;
        let data = self
            .codec
            .resize(image, &key)
            .await
            .map_err(|error| match error {
                CodecError::Unsupported => invalid(
                    "Unsupported image format".to_owned(),
                    [("allowed_formats", json!(ALLOWED_FORMATS))],
                ),
                CodecError::Failed(reason) => {
                    tracing::error!("Failed to process image: {reason}");
                    AppError::ImageProcessingFailed
                }
            })?;
        if request.cacheable {
            self.cache
                .save(&key, &data)
                .await
                .map_err(AppError::unexpected)?;
        }
        Ok(Cover {
            data,
            format: key.format,
        })
    }
}

/// A 400 with code 3000 and these details
fn invalid<const N: usize>(message: String, details: [(&str, Value); N]) -> AppError {
    AppError::InvalidInputDetails {
        message,
        details: details
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    }
}

fn source_error(refusal: SourceRefusal, request: &CoverRequest) -> AppError {
    let url = json!(request.src);
    match refusal {
        SourceRefusal::DomainNotAllowed(_) => invalid(
            refusal.to_string(),
            [("allowed_domains", json!(ALLOWED_DOMAINS)), ("url", url)],
        ),
        SourceRefusal::Empty | SourceRefusal::Malformed | SourceRefusal::NotHttps => {
            invalid(refusal.to_string(), [("url", url)])
        }
    }
}

fn dimension_error(refusal: DimensionRefusal, request: &CoverRequest) -> AppError {
    let (width, height) = (json!(request.width), json!(request.height));
    match refusal {
        DimensionRefusal::NotPositive => {
            invalid(refusal.to_string(), [("width", width), ("height", height)])
        }
        DimensionRefusal::TooLarge => invalid(
            refusal.to_string(),
            [
                ("width", width),
                ("height", height),
                ("max", json!(MAX_DIMENSION)),
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Fakes {
        fetched: Mutex<Vec<String>>,
        saved: Mutex<Vec<CoverKey>>,
        cached: Option<Vec<u8>>,
        fetch_error: Option<fn() -> FetchError>,
        codec_error: Option<fn() -> CodecError>,
    }

    impl CoverSource for &Fakes {
        async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
            self.fetched.lock().unwrap().push(url.to_owned());
            match self.fetch_error {
                Some(error) => Err(error()),
                None => Ok(b"original".to_vec()),
            }
        }
    }

    impl CoverCodec for &Fakes {
        async fn resize(&self, data: Vec<u8>, key: &CoverKey) -> Result<Vec<u8>, CodecError> {
            match self.codec_error {
                Some(error) => Err(error()),
                None => Ok([data, format!("@{}x{}", key.width, key.height).into_bytes()].concat()),
            }
        }
    }

    impl CoverCache for &Fakes {
        async fn load(&self, _: &CoverKey) -> Result<Option<Vec<u8>>, std::io::Error> {
            Ok(self.cached.clone())
        }
        async fn save(&self, key: &CoverKey, _: &[u8]) -> Result<(), std::io::Error> {
            self.saved.lock().unwrap().push(key.clone());
            Ok(())
        }
    }

    fn request(src: &str) -> CoverRequest {
        CoverRequest {
            src: src.to_owned(),
            width: 250,
            height: 250,
            quality: 90,
            accept_webp: true,
            cacheable: true,
        }
    }

    fn details(error: AppError) -> (String, Map<String, Value>) {
        match error {
            AppError::InvalidInputDetails { message, details } => (message, details),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_cover_is_fetched_snapped_and_cached() {
        let fakes = Fakes::default();
        let service = CoverService::new(&fakes, &fakes, &fakes);
        let cover = service
            .cover(&request("https://i.discogs.com/x.jpg?v=2"))
            .await
            .unwrap();
        assert_eq!(cover.data, b"original@300x300");
        assert_eq!(cover.format, CoverFormat::Webp);
        assert_eq!(
            *fakes.fetched.lock().unwrap(),
            ["https://i.discogs.com/x.jpg"]
        );
        assert_eq!(
            *fakes.saved.lock().unwrap(),
            [CoverKey {
                src: "https://i.discogs.com/x.jpg".to_owned(),
                width: 300,
                height: 300,
                quality: 85,
                format: CoverFormat::Webp,
            }]
        );
    }

    #[tokio::test]
    async fn a_fresh_cached_cover_is_not_fetched_again() {
        let fakes = Fakes {
            cached: Some(b"cached".to_vec()),
            ..Fakes::default()
        };
        let service = CoverService::new(&fakes, &fakes, &fakes);
        let mut asked = request("https://i.discogs.com/x.jpg");
        asked.accept_webp = false;
        let cover = service.cover(&asked).await.unwrap();
        assert_eq!(
            (cover.data, cover.format),
            (b"cached".to_vec(), CoverFormat::Jpeg)
        );
        assert!(fakes.fetched.lock().unwrap().is_empty());
        // Without cache=true the disk is neither read nor written
        asked.cacheable = false;
        assert_eq!(
            service.cover(&asked).await.unwrap().data,
            b"original@300x300"
        );
        assert!(fakes.saved.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn refusals_carry_the_details_of_python() {
        let fakes = Fakes::default();
        let service = CoverService::new(&fakes, &fakes, &fakes);
        let (message, found) = details(
            service
                .cover(&request("https://evil.org/x.jpg"))
                .await
                .unwrap_err(),
        );
        assert_eq!(message, "Domain not allowed: evil.org");
        assert_eq!(
            Value::Object(found),
            json!({"allowed_domains": ["i.discogs.com"], "url": "https://evil.org/x.jpg"})
        );
        let mut large = request("https://i.discogs.com/x.jpg");
        large.height = 4000;
        let (message, found) = details(service.cover(&large).await.unwrap_err());
        assert_eq!(message, "Dimensions exceed maximum allowed size (2048)");
        assert_eq!(
            Value::Object(found),
            json!({"width": 250, "height": 4000, "max": 2048})
        );
        assert!(fakes.fetched.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn fetch_and_codec_failures_become_the_errors_of_python() {
        let fakes = Fakes {
            fetch_error: Some(|| FetchError::Failed("Server error '503'".to_owned())),
            ..Fakes::default()
        };
        let service = CoverService::new(&fakes, &fakes, &fakes);
        let error = service
            .cover(&request("https://i.discogs.com/x.jpg"))
            .await
            .unwrap_err();
        assert!(
            matches!(error, AppError::ExternalService { ref message, .. } if message == "Failed to fetch image")
        );

        let fakes = Fakes {
            fetch_error: Some(|| FetchError::TooLarge {
                size: json!("20000000"),
            }),
            ..Fakes::default()
        };
        let service = CoverService::new(&fakes, &fakes, &fakes);
        let (message, found) = details(
            service
                .cover(&request("https://i.discogs.com/x.jpg"))
                .await
                .unwrap_err(),
        );
        assert_eq!(
            message,
            "Image size exceeds maximum allowed (10485760 bytes)"
        );
        assert_eq!(Value::Object(found), json!({"size": "20000000"}));

        let fakes = Fakes {
            codec_error: Some(|| CodecError::Unsupported),
            ..Fakes::default()
        };
        let service = CoverService::new(&fakes, &fakes, &fakes);
        let (message, found) = details(
            service
                .cover(&request("https://i.discogs.com/x.jpg"))
                .await
                .unwrap_err(),
        );
        assert_eq!(message, "Unsupported image format");
        assert_eq!(
            Value::Object(found),
            json!({"allowed_formats": ["JPEG", "PNG", "WEBP"]})
        );

        let fakes = Fakes {
            codec_error: Some(|| CodecError::Failed("truncated".to_owned())),
            ..Fakes::default()
        };
        let service = CoverService::new(&fakes, &fakes, &fakes);
        let error = service
            .cover(&request("https://i.discogs.com/x.jpg"))
            .await
            .unwrap_err();
        assert!(matches!(error, AppError::ImageProcessingFailed));
        assert!(fakes.saved.lock().unwrap().is_empty());
    }
}
