use crate::http::server::common::error::AppError;
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use hyper::StatusCode;
use serde::de::DeserializeOwned;

/// Body limit for the small, fixed-shape payloads: register, nonce exchange
/// and the internal show request. Every field of those DTOs is a short string.
pub(crate) const SMALL_BODY_LIMIT: usize = 64 * 1024;

/// Body limit for prepare-upload, whose payload grows with the number of
/// offered files and carries the `preview` field, which the app uses to embed
/// a whole text message.
pub(crate) const PREPARE_UPLOAD_BODY_LIMIT: usize = 32 * 1024 * 1024;

pub(crate) trait CollectToJson {
    /// Reads at most `limit` bytes of the body and parses them as JSON.
    ///
    /// The limit is what keeps a peer from exhausting this device's memory:
    /// these bodies are buffered whole, and the endpoints are reachable by
    /// anyone on the network (any valid certificate is accepted, and the web
    /// pages make client certificates optional altogether).
    async fn collect_to_json<T: DeserializeOwned>(self, limit: usize) -> Result<T, AppError>;
}

impl CollectToJson for Incoming {
    async fn collect_to_json<T: DeserializeOwned>(self, limit: usize) -> Result<T, AppError> {
        let bytes = Limited::new(self, limit)
            .collect()
            .await
            .map_err(|err| {
                if err.is::<http_body_util::LengthLimitError>() {
                    tracing::warn!("Request body exceeds the limit of {limit} bytes");
                    return AppError::Message(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "Request body too large".to_string(),
                    );
                }
                tracing::warn!("Failed to read request body: {err}");
                AppError::Status(StatusCode::BAD_REQUEST)
            })?
            .to_bytes();

        serde_json::from_slice::<T>(&bytes).map_err(|err| {
            tracing::warn!("Failed to parse JSON body: {err:#}");
            AppError::BadRequest("Invalid JSON body".to_string())
        })
    }
}
