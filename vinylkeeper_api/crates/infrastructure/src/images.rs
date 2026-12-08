//! The adapters of the cover proxy: the fetch from the Discogs CDN, the decoding and encoding of
//! the image, and the disk cache shared with the Python backend (same file names).

use std::io::{Cursor, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use image::imageops::FilterType;
use image::{ImageFormat, ImageReader, Limits, RgbImage};
use reqwest::header::{CONTENT_LENGTH, HeaderValue, USER_AGENT};
use reqwest::redirect::Policy;
use serde_json::Value;
use sha2::{Digest, Sha256};
use vinylkeeper_application::images::{
    CodecError, CoverCache, CoverCodec, CoverKey, CoverSource, FetchError,
};
use vinylkeeper_domain::images::{CoverFormat, MAX_IMAGE_SIZE, thumbnail_size};

#[derive(Debug, thiserror::Error)]
pub enum CoverSourceError {
    #[error("cannot build the HTTP client of the covers: {0}")]
    Client(#[from] reqwest::Error),
    #[error("invalid USER_AGENT for the covers")]
    UserAgent(#[from] reqwest::header::InvalidHeaderValue),
}

/// The Discogs CDN, with the timeouts of the shared httpx client of Python and no redirect
#[derive(Clone)]
pub struct HttpCoverSource {
    client: reqwest::Client,
}

impl HttpCoverSource {
    /// Python sends the User-Agent of httpx; the API's own is sent here, as to the Discogs API
    pub fn new(user_agent: &str) -> Result<Self, CoverSourceError> {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_str(user_agent)?);
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .redirect(Policy::none())
            .default_headers(headers)
            .build()?;
        Ok(Self { client })
    }
}

impl CoverSource for HttpCoverSource {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let failed = |error: reqwest::Error| FetchError::Failed(error.to_string());
        let mut response = self.client.get(url).send().await.map_err(failed)?;
        if !response.status().is_success() {
            return Err(FetchError::Failed(crate::http_status::status_error(
                &response,
            )));
        }
        let announced = response
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        if let Some(text) = announced
            && text
                .trim()
                .parse::<u64>()
                .is_ok_and(|size| size > MAX_IMAGE_SIZE as u64)
        {
            return Err(FetchError::TooLarge {
                size: Value::String(text),
            });
        }
        // Read by chunks, so that a body larger than announced is cut at the limit
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_IMAGE_SIZE {
                return Err(FetchError::TooLarge {
                    size: Value::from(body.len()),
                });
            }
        }
        Ok(body)
    }
}

/// Decoding and resizing as Pillow does them in _process_image: JPEG, PNG or WebP only,
/// converted to RGB, Lanczos down to the thumbnail size, then WebP (method 4) or JPEG
#[derive(Debug, Clone, Copy, Default)]
pub struct ImageCoverCodec;

impl CoverCodec for ImageCoverCodec {
    async fn resize(&self, data: Vec<u8>, key: &CoverKey) -> Result<Vec<u8>, CodecError> {
        let key = key.clone();
        // Decoding and encoding take milliseconds of CPU: off the threads that serve requests
        tokio::task::spawn_blocking(move || process(&data, &key))
            .await
            .map_err(|error| CodecError::Failed(error.to_string()))?
    }
}

fn process(data: &[u8], key: &CoverKey) -> Result<Vec<u8>, CodecError> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|error| CodecError::Failed(error.to_string()))?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)
    ) {
        return Err(CodecError::Unsupported);
    }
    // The default allocation limit of the crate (512 MiB) stops decompression bombs, as
    // Pillow's MAX_IMAGE_PIXELS does
    reader.limits(Limits::default());
    let decoded = reader
        .decode()
        .map_err(|error| CodecError::Failed(error.to_string()))?;
    let mut rgb = decoded.into_rgb8();
    if let Some((width, height)) = thumbnail_size(rgb.width(), rgb.height(), key.width, key.height)
    {
        rgb = image::imageops::resize(&rgb, width, height, FilterType::Lanczos3);
    }
    match key.format {
        CoverFormat::Webp => encode_webp(&rgb, key.quality),
        CoverFormat::Jpeg => encode_jpeg(&rgb, key.quality),
    }
}

fn encode_webp(image: &RgbImage, quality: u8) -> Result<Vec<u8>, CodecError> {
    let mut config = webp::WebPConfig::new()
        .map_err(|()| CodecError::Failed("libwebp refused its default configuration".to_owned()))?;
    config.quality = f32::from(quality);
    config.method = 4;
    webp::Encoder::from_rgb(image.as_raw(), image.width(), image.height())
        .encode_advanced(&config)
        .map(|encoded| encoded.to_vec())
        .map_err(|error| CodecError::Failed(format!("WebP encoding failed: {error:?}")))
}

fn encode_jpeg(image: &RgbImage, quality: u8) -> Result<Vec<u8>, CodecError> {
    let mut encoded = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, quality)
        .encode_image(image)
        .map_err(|error| CodecError::Failed(error.to_string()))?;
    Ok(encoded)
}

/// Disk budget: past it, the least recently saved files are removed down to PRUNE_TARGET_RATIO
/// of it. Checked on about one save in PRUNE_ONE_IN, which needs no counter shared between
/// processes.
const MAX_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const PRUNE_TARGET_RATIO: f64 = 0.8;
const PRUNE_ONE_IN: u32 = 200;

/// One file per cover, named by the sha256 of `src|width|height|quality|format` as in Python,
/// dated by its modification time: past the lifetime it is fetched again
#[derive(Debug, Clone)]
pub struct DiskCoverCache {
    dir: PathBuf,
    lifetime: Duration,
}

impl DiskCoverCache {
    pub fn new(dir: PathBuf, lifetime: Duration) -> Self {
        Self { dir, lifetime }
    }

    fn path(&self, key: &CoverKey) -> PathBuf {
        let name = format!(
            "{}|{}|{}|{}|{}",
            key.src,
            key.width,
            key.height,
            key.quality,
            key.format.name()
        );
        let digest = Sha256::digest(name.as_bytes());
        let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        self.dir.join(format!("{hex}.{}", key.format.name()))
    }
}

impl CoverCache for DiskCoverCache {
    async fn load(&self, key: &CoverKey) -> Result<Option<Vec<u8>>, std::io::Error> {
        let path = self.path(key);
        let lifetime = self.lifetime;
        blocking(move || {
            let saved_at = match std::fs::metadata(&path) {
                Ok(metadata) => metadata.modified()?,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error),
            };
            if age(saved_at) >= lifetime {
                return Ok(None);
            }
            // Removed meanwhile by a prune: a miss, the cover is fetched again
            match std::fs::read(&path) {
                Ok(data) => Ok(Some(data)),
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        })
        .await
    }

    async fn save(&self, key: &CoverKey, data: &[u8]) -> Result<(), std::io::Error> {
        let path = self.path(key);
        let dir = self.dir.clone();
        let lifetime = self.lifetime;
        let data = data.to_vec();
        blocking(move || {
            std::fs::create_dir_all(&dir)?;
            // Written aside then renamed: a cover being written is never read half done
            let partial = path.with_extension(format!("{}.part", getrandom::u64().unwrap_or(0)));
            std::fs::write(&partial, &data)?;
            if let Err(error) = std::fs::rename(&partial, &path) {
                let _ = std::fs::remove_file(&partial);
                return Err(error);
            }
            if getrandom::u32().is_ok_and(|draw| draw % PRUNE_ONE_IN == 0) {
                prune(&dir, lifetime);
            }
            Ok(())
        })
        .await
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, std::io::Error> + Send + 'static,
) -> Result<T, std::io::Error> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(std::io::Error::other)?
}

/// Time since the save; a date in the future counts as just saved, as in Python
fn age(saved_at: SystemTime) -> Duration {
    SystemTime::now()
        .duration_since(saved_at)
        .unwrap_or(Duration::ZERO)
}

/// Removes the expired files, then the oldest ones while the cache exceeds its budget
fn prune(dir: &Path, lifetime: Duration) {
    match prune_files(dir, lifetime) {
        Ok(0) => {}
        Ok(removed) => tracing::info!("Image cache pruned: {removed} files removed"),
        Err(error) => tracing::error!("Failed to prune image cache: {error}"),
    }
}

fn prune_files(dir: &Path, lifetime: Duration) -> Result<usize, std::io::Error> {
    let mut entries = Vec::new();
    let mut total: u64 = 0;
    let mut removed = 0;
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let metadata = match std::fs::metadata(&path) {
            Ok(metadata) => metadata,
            // Removed meanwhile by another process
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let saved_at = metadata.modified()?;
        if age(saved_at) > lifetime {
            remove(&path)?;
            removed += 1;
            continue;
        }
        entries.push((saved_at, metadata.len(), path));
        total += metadata.len();
    }
    if total > MAX_CACHE_BYTES {
        // Truncated to whole bytes, the comparison of Python against a float budget
        let target = (MAX_CACHE_BYTES as f64 * PRUNE_TARGET_RATIO) as u64;
        entries.sort();
        for (_, size, path) in entries {
            if total <= target {
                break;
            }
            remove(&path)?;
            total -= size;
            removed += 1;
        }
    }
    Ok(removed)
}

/// `unlink(missing_ok=True)`
fn remove(path: &Path) -> Result<(), std::io::Error> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    fn key(format: CoverFormat, width: u32, height: u32) -> CoverKey {
        CoverKey {
            src: "https://i.discogs.com/a/b.jpg".to_owned(),
            width,
            height,
            quality: 85,
            format,
        }
    }

    fn sample(format: ImageFormat, width: u32, height: u32) -> Vec<u8> {
        let image = RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        });
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[tokio::test]
    async fn covers_are_resized_and_encoded_as_asked() {
        let png = sample(ImageFormat::Png, 600, 590);
        let webp = ImageCoverCodec
            .resize(png.clone(), &key(CoverFormat::Webp, 128, 128))
            .await
            .unwrap();
        assert_eq!(&webp[..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");
        let decoded = image::load_from_memory(&webp).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (128, 126));

        let jpeg = ImageCoverCodec
            .resize(png, &key(CoverFormat::Jpeg, 500, 500))
            .await
            .unwrap();
        let decoded = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).unwrap();
        // Never enlarged
        assert_eq!((decoded.width(), decoded.height()), (500, 492));
    }

    #[tokio::test]
    async fn other_formats_and_broken_images_are_refused() {
        let gif = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;".to_vec();
        assert!(matches!(
            ImageCoverCodec
                .resize(gif, &key(CoverFormat::Webp, 128, 128))
                .await,
            Err(CodecError::Unsupported)
        ));
        let mut truncated = sample(ImageFormat::Jpeg, 300, 300);
        truncated.truncate(40);
        assert!(matches!(
            ImageCoverCodec
                .resize(truncated, &key(CoverFormat::Webp, 128, 128))
                .await,
            Err(CodecError::Failed(_))
        ));
    }

    #[tokio::test]
    async fn the_cache_names_files_as_python_and_expires_them() {
        let dir = std::env::temp_dir().join(format!("vk-covers-{}", getrandom::u64().unwrap()));
        let cache = DiskCoverCache::new(dir.clone(), Duration::from_secs(3600));
        let webp = key(CoverFormat::Webp, 300, 300);
        assert_eq!(cache.load(&webp).await.unwrap(), None);
        cache.save(&webp, b"cover").await.unwrap();
        assert_eq!(
            cache.load(&webp).await.unwrap().as_deref(),
            Some(&b"cover"[..])
        );
        // hashlib.sha256(b"https://i.discogs.com/a/b.jpg|300|300|85|webp").hexdigest()
        assert_eq!(
            cache.path(&webp).file_name().unwrap().to_str().unwrap(),
            "3de6c717a5fbf9a1efd999a86f8f3fe16e4cbe45f37ea55dbfb24873d680468d.webp"
        );
        let expired = DiskCoverCache::new(dir.clone(), Duration::ZERO);
        assert_eq!(expired.load(&webp).await.unwrap(), None);
        assert_eq!(prune_files(&dir, Duration::ZERO).unwrap(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A one-shot HTTP server answering the given response
    fn serve(response: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request).unwrap();
            let _ = stream.write_all(&response);
        });
        format!("http://{address}/a.jpg")
    }

    #[tokio::test]
    async fn fetches_refuse_errors_and_oversized_bodies() {
        let source = HttpCoverSource::new("VinylKeeper/test").unwrap();
        let ok = serve(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nimage".to_vec());
        assert_eq!(source.fetch(&ok).await.unwrap(), b"image");

        let missing = serve(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n".to_vec());
        match source.fetch(&missing).await {
            Err(FetchError::Failed(message)) => {
                assert!(message.starts_with("Client error '404 Not Found' for url"));
            }
            other => panic!("unexpected {other:?}"),
        }

        let announced = serve(b"HTTP/1.1 200 OK\r\ncontent-length: 20000000\r\n\r\n".to_vec());
        match source.fetch(&announced).await {
            Err(FetchError::TooLarge { size }) => assert_eq!(size, Value::from("20000000")),
            other => panic!("unexpected {other:?}"),
        }
    }
}
