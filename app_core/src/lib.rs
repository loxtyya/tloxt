pub mod auth;
mod cache;
pub mod chats;
pub mod config;
pub mod error;
pub mod media;
pub mod update;

pub use chats::send_message;
pub use update::handle_update;

pub use error::{AppError, AppResult};

use std::{collections::HashMap, sync::Arc};

use grammers_client::{Client, SenderPool, client::UpdateStream};
use grammers_mtsender::{ConnectionParams, UpdatesConfiguration};
use grammers_session::{storages::SqliteSession, types::PeerId};

use crate::{
    auth::qr_login,
    cache::Cache,
    chats::{ChatHistory, DialogPages, DialogRow, MessageRow},
    config::Config,
};

pub struct Telegram {
    pub client: Client,
    pub dialogs: Vec<DialogRow>,
    dialog_pages: DialogPages,
    cache: Cache,
    histories: HashMap<PeerId, ChatHistory>,
    search_results: Vec<MessageRow>,
    pub config: Config,

    pub updates: UpdateStream,
}

impl Telegram {
    pub async fn new() -> AppResult<Self> {
        let config = Config::init()?;

        // Session data's saving
        let session = Arc::new(SqliteSession::open(&config.session_save_path).await?);

        // Фиксированные параметры — они не должны меняться между запусками
        let params = ConnectionParams {
            device_model: "arch_linux".to_string(), // любое постоянное имя
            system_version: "6.6.6".to_string(),
            app_version: "0.1".to_string(),
            system_lang_code: "en".to_string(),
            lang_code: "en".to_string(),
            ..Default::default() // для необязательных полей (например, proxy_url)
        };

        // Connection
        let SenderPool {
            runner,
            handle,
            updates,
        } = SenderPool::with_configuration(Arc::clone(&session), config.api_id, params);

        // init the client
        let client = Client::new(handle);

        tokio::spawn(runner.run());

        // connecting to telegram before even start the app
        // Replay changes received while the persisted cache was offline.
        println!("\nConnecting to Telegram...");
        let mut updates = client
            .stream_updates(updates, UpdatesConfiguration { catch_up: true })
            .await
            .map_err(AppError::UpdateStream)?;
        // Authentication
        if !client.is_authorized().await? {
            qr_login(
                &client,
                &session,
                &mut updates,
                config.api_id,
                &config.api_hash,
            )
            .await?;
        } else {
            println!("Existing session loaded!");
        }

        let account = client.get_me().await?.id().bare_id_unchecked();
        let cache = Cache::new(&config.cache_path, account);
        let saved = cache.load().await?;
        let dialog_pages = DialogPages::new(&client);
        let mut telegram = Telegram {
            client,
            dialogs: saved.dialogs,
            dialog_pages,
            histories: saved.histories,
            cache,
            search_results: Vec::new(),
            config,
            updates,
        };
        if telegram.dialogs.is_empty() {
            telegram.load_next_dialogs().await?;
        }
        Ok(telegram)
    }
}
