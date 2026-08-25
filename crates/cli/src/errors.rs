use aws_smithy_runtime_api::client::result::SdkError;
use aws_smithy_runtime_api::http::Response;
use aws_smithy_types::error::display::DisplayErrorContext;
use image::error::ImageError;
use serde_json::Error as SerdeJsonError;
use serde_yaml::Error as SerdeYamlError;
use std::error::Error as StdError;
use std::fmt;
use std::io::Error as IoError;

/// Results returned by this library.
pub type Result<T> = std::result::Result<T, Error>;

/// The error type returned by the library.
#[derive(Debug)]
pub enum Error {
    /// An error occurred when interacting with S3.
    S3Error(String),
    /// An IO error occurred.
    IoError(String),
    /// An error occurred during JSON serialization/deserialization.
    SerializationError(String),
    /// An error occurred during YAML processing.
    YamlError(String),
    /// An error occurred during image processing.
    ImageError(String),
    /// A configuration error occurred.
    ConfigError(String),
    /// A generic error.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::S3Error(e) => write!(f, "S3 error: {e}"),
            Self::IoError(e) => write!(f, "IO error: {e}"),
            Self::SerializationError(e) => write!(f, "Serialization error: {e}"),
            Self::YamlError(e) => write!(f, "YAML error: {e}"),
            Self::ImageError(e) => write!(f, "Image error: {e}"),
            Self::ConfigError(e) => write!(f, "Config error: {e}"),
            Self::Other(e) => write!(f, "Other error: {e}"),
        }
    }
}

impl StdError for Error {}

impl From<IoError> for Error {
    fn from(e: IoError) -> Self {
        Self::IoError(e.to_string())
    }
}

impl From<ImageError> for Error {
    fn from(e: ImageError) -> Self {
        Self::ImageError(e.to_string())
    }
}

impl From<SerdeJsonError> for Error {
    fn from(e: SerdeJsonError) -> Self {
        Self::SerializationError(e.to_string())
    }
}

impl From<SerdeYamlError> for Error {
    fn from(e: SerdeYamlError) -> Self {
        Self::YamlError(e.to_string())
    }
}

impl From<aws_sdk_s3::Error> for Error {
    fn from(e: aws_sdk_s3::Error) -> Self {
        Self::S3Error(DisplayErrorContext(e).to_string())
    }
}

impl<T: StdError + Send + Sync + 'static> From<SdkError<T, Response>> for Error {
    fn from(e: SdkError<T, Response>) -> Self {
        Self::S3Error(DisplayErrorContext(e).to_string())
    }
}

impl From<toml::de::Error> for Error {
    fn from(e: toml::de::Error) -> Self {
        Self::ConfigError(e.to_string())
    }
}

impl From<aws_sdk_s3::primitives::ByteStreamError> for Error {
    fn from(e: aws_sdk_s3::primitives::ByteStreamError) -> Self {
        Self::S3Error(DisplayErrorContext(e).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_display_error() {
        let err = Error::IoError("test io error".to_string());
        assert_eq!(format!("{err}"), "IO error: test io error");
    }

    #[test]
    fn test_from_io_error() {
        let io_err = IoError::other("io error");
        let err: Error = io_err.into();
        match err {
            Error::IoError(msg) => assert!(msg.contains("io error")),
            _ => panic!("Unexpected error type"),
        }
    }
}
