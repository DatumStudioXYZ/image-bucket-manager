use aws_smithy_runtime_api::client::result::SdkError;
use aws_smithy_runtime_api::http::Response;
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
    S3Error(Box<dyn StdError + Send + Sync>),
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
            Error::S3Error(e) => write!(f, "S3 error: {e}"),
            Error::IoError(e) => write!(f, "IO error: {e}"),
            Error::SerializationError(e) => write!(f, "Serialization error: {e}"),
            Error::YamlError(e) => write!(f, "YAML error: {e}"),
            Error::ImageError(e) => write!(f, "Image error: {e}"),
            Error::ConfigError(e) => write!(f, "Config error: {e}"),
            Error::Other(e) => write!(f, "Other error: {e}"),
        }
    }
}

impl StdError for Error {}

impl From<IoError> for Error {
    fn from(e: IoError) -> Self {
        Error::IoError(e.to_string())
    }
}

impl From<ImageError> for Error {
    fn from(e: ImageError) -> Self {
        Error::ImageError(e.to_string())
    }
}

impl From<SerdeJsonError> for Error {
    fn from(e: SerdeJsonError) -> Self {
        Error::SerializationError(e.to_string())
    }
}

impl From<SerdeYamlError> for Error {
    fn from(e: SerdeYamlError) -> Self {
        Error::YamlError(e.to_string())
    }
}

impl From<aws_sdk_s3::Error> for Error {
    fn from(e: aws_sdk_s3::Error) -> Self {
        Error::S3Error(Box::new(e))
    }
}

impl<T: StdError + Send + Sync + 'static> From<SdkError<T, Response>> for Error {
    fn from(e: SdkError<T, Response>) -> Self {
        Error::S3Error(Box::new(e))
    }
}

impl From<toml::de::Error> for Error {
    fn from(e: toml::de::Error) -> Self {
        Error::ConfigError(e.to_string())
    }
}

impl From<aws_sdk_s3::primitives::ByteStreamError> for Error {
    fn from(e: aws_sdk_s3::primitives::ByteStreamError) -> Self {
        Error::S3Error(Box::new(e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_display_error() {
        let err = Error::IoError("test io error".to_string());
        assert_eq!(format!("{}", err), "IO error: test io error");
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
