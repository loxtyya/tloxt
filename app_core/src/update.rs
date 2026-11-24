use grammers_client::Client;
use grammers_client::update::Update;
use tokio::sync::mpsc;

pub async fn handle_update(client: Client, update: Update, sender: mpsc::Sender<String>) {
    println!("test");
}
