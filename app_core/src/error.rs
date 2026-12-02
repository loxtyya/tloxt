use std::{io, num::ParseIntError, time::SystemTimeError};

use grammers_client::{InvocationError, SignInError};
use grammers_session::storages::SqliteSessionError;
use thiserror::Error;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("API_ID must be a positive integer")]
    InvalidApiId {
        #[source]
        source: Option<ParseIntError>,
    },
    #[error("API_HASH is empty")]
    MissingApiHash,
    #[error("Telegram request failed: {0}")]
    Telegram(#[from] InvocationError),
    #[error("Telegram session error: {0}")]
    Session(#[from] SqliteSessionError),
    #[error("Could not start the Telegram update stream: {0}")]
    UpdateStream(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("Telegram sign-in failed: {0}")]
    SignIn(#[from] SignInError),
    #[error("Unexpected response from Telegram while {0}")]
    UnexpectedLoginResponse(&'static str),
    #[error("Telegram requires account registration")]
    RegistrationRequired,
    #[error("Could not generate the login QR code: {0}")]
    Qr(#[from] qrcode::types::QrError),
    #[error("The system clock is invalid: {0}")]
    Clock(#[from] SystemTimeError),
    #[error("Could not resolve the chat for message {id}: {source}")]
    MessagePeer {
        id: i32,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("Chat for message {0} is unavailable")]
    MissingMessagePeer(i32),
    #[error("The Telegram update receiver has closed")]
    UpdateReceiverClosed,
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("Cache format error: {0}")]
    CacheFormat(#[from] serde_json::Error),
    #[error("Could not replace a cache file: {0}")]
    CacheWrite(#[from] tempfile::PersistError),
    #[error("Background task failed: {0}")]
    BackgroundTask(#[from] tokio::task::JoinError),
}
