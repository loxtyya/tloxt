use grammers_client::Client;
use grammers_session::types::PeerRef;

use crate::AppResult;

pub async fn send_message(client: &Client, peer: PeerRef, message: &str) -> AppResult<()> {
    client.send_message(peer, message).await?;

    Ok(())
}

// TODO:
pub async fn record_voice() {}
