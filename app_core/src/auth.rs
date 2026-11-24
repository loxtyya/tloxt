use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use grammers_client::{Client, client::UpdateStream, tl, update::Update};
use qrcode::{QrCode, render::unicode};

use crate::AppResult;

fn print_qr(url: &str) -> AppResult<()> {
    let qr = QrCode::new(url.as_bytes())?;

    let image = qr.render::<unicode::Dense1x2>().quiet_zone(true).build();

    println!("{image}");

    Ok(())
}

pub async fn qr_login(
    client: &Client,
    updates: &mut UpdateStream,
    api_id: i32,
    api_hash: &str,
) -> AppResult<()> {
    loop {
        let request = tl::functions::auth::ExportLoginToken {
            api_id,
            api_hash: api_hash.to_string(),
            except_ids: Vec::new(),
        };

        let result = client.invoke(&request).await?;

        let (token, expires) = match result {
            tl::enums::auth::LoginToken::Token(token) => (token.token, token.expires),
            other => {
                return Err(format!("Unexpected QR response: {other:?}").into());
            }
        };

        let url = format!("tg://login?token={}", URL_SAFE_NO_PAD.encode(&token));

        println!("\n=== SCAN QR CODE ===");
        print_qr(&url)?;

        println!("Scan this QR code using Telegram.");

        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i32;

        let seconds_left = expires.saturating_sub(now) as u64;

        let accepted = loop {
            match tokio::time::timeout(Duration::from_secs(seconds_left), updates.next()).await {
                Ok(Ok(Update::Raw(raw))) if matches!(raw.raw, tl::enums::Update::LoginToken) => {
                    break true;
                }

                Ok(Ok(_)) => continue,

                Ok(Err(err)) => return Err(err.into()),

                Err(_) => break false,
            }
        };

        if !accepted {
            println!("\nQR expired. Generating a new one...");
            continue;
        }

        println!("\nQR accepted. Completing login...");

        let result = client.invoke(&request).await?;

        let authorization = match result {
            tl::enums::auth::LoginToken::Success(success) => success.authorization,

            tl::enums::auth::LoginToken::MigrateTo(migrate) => {
                println!("Switching to DC {}...", migrate.dc_id);

                let import = tl::functions::auth::ImportLoginToken {
                    token: migrate.token,
                };

                match client.invoke_in_dc(migrate.dc_id, &import).await? {
                    tl::enums::auth::LoginToken::Success(success) => success.authorization,

                    other => {
                        return Err(format!("Unexpected import response: {other:?}").into());
                    }
                }
            }

            other => {
                return Err(format!("Unexpected login response: {other:?}").into());
            }
        };

        match authorization {
            tl::enums::auth::Authorization::Authorization(_) => {
                println!("Successfully authorized!");
                return Ok(());
            }

            tl::enums::auth::Authorization::SignUpRequired(_) => {
                return Err("Telegram requires account registration.".into());
            }
        }
    }
}
