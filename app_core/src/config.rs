use std::{
    io::{self, Write},
    path::PathBuf,
};

use crate::{AppError, AppResult};

/// Struct that contains datas from .env file
pub struct Config {
    pub api_id: i32,
    pub api_hash: String,
    // contains path for session datas
    pub session_save_path: String,
    pub cache_path: PathBuf,

    // path for downloading media
    pub media_download_path: String,
}

fn input(prompt: &str) -> AppResult<String> {
    print!("{prompt}");
    io::stdout().flush()?;

    let mut value = String::new();
    io::stdin().read_line(&mut value)?;

    Ok(value.trim().to_string())
}

impl Config {
    pub fn init() -> AppResult<Self> {
        // init datas from .env file
        dotenvy::dotenv().ok();

        let api_id = match std::env::var("API_ID") {
            Ok(id) => id,
            Err(_) => input("API ID: ")?,
        };
        let api_id: i32 = api_id
            .trim()
            .parse()
            .map_err(|source| AppError::InvalidApiId {
                source: Some(source),
            })?;
        if api_id <= 0 {
            return Err(AppError::InvalidApiId { source: None });
        }

        let api_hash = match std::env::var("API_HASH") {
            Ok(hash) => hash,
            Err(_) => input("API HASH: ")?,
        };
        if api_hash.trim().is_empty() {
            return Err(AppError::MissingApiHash);
        }

        let session_save_path = match std::env::var("SESSION_SAVE_PATH") {
            Ok(path) => path,
            Err(_) => "telegram.session".to_owned(),
        };

        let media_download_path = match std::env::var("MEDIA_PATH") {
            Ok(path) => path,
            Err(_) => "~/Downloads/".to_owned(),
        };

        Ok(Config {
            api_id,
            api_hash,
            session_save_path,
            cache_path: std::env::var_os("CACHE_PATH")
                .filter(|path| !path.is_empty())
                .map_or_else(|| PathBuf::from("./telegram-cache"), PathBuf::from),
            media_download_path,
        })
    }
}
