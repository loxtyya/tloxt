pub mod auth;
pub mod chats;
pub mod config;
pub mod media;
pub mod update;

pub use chats::send_message;
pub use update::handle_update;

type AppResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

use std::sync::Arc;

use grammers_client::{Client, SenderPool, client::UpdateStream};
use grammers_mtsender::{ConnectionParams, UpdatesConfiguration};
use grammers_session::storages::SqliteSession;

use crate::{auth::qr_login, chats::DialogRow, config::Config};

pub struct Telegram {
    pub client: Client,
    pub dialogs: Vec<DialogRow>,
    pub config: Config,

    pub updates: UpdateStream,
}

impl Telegram {
    pub async fn new() -> AppResult<Self> {
        let config = Config::init();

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
        // catch_up is false because we don't need updates while user was offline
        println!("\nConnecting to Telegram...");
        let mut updates = client
            .stream_updates(updates, UpdatesConfiguration { catch_up: false })
            .await?;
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

        let dialogs = Telegram::get_dialogs(&client).await.unwrap();

        Ok(Telegram {
            client,
            dialogs,
            config,
            updates,
        })
    }
}
