use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use grammers_client::{
    Client,
    client::{PasswordToken, SignInError, UpdateStream},
    tl,
    update::Update,
};
use grammers_session::{Session, storages::SqliteSession};
use qrcode::{QrCode, render::unicode};

use crate::{AppError, AppResult};

fn print_qr(url: &str) -> AppResult<()> {
    let qr = QrCode::new(url.as_bytes())?;

    let image = qr.render::<unicode::Dense1x2>().quiet_zone(true).build();

    println!("{image}");

    Ok(())
}

async fn enter_password(client: &Client) -> AppResult<()> {
    let mut token = PasswordToken::new(
        client
            .invoke(&tl::functions::account::GetPassword {})
            .await?
            .into(),
    );

    loop {
        let password = tokio::task::spawn_blocking(|| {
            rpassword::prompt_password("Telegram two-step verification password: ")
        })
        .await??;
        match client.check_password(token, password).await {
            Ok(_) => {
                println!("Successfully authorized!");
                return Ok(());
            }
            Err(SignInError::InvalidPassword(retry_token)) => {
                println!("Incorrect password. Try again.");
                token = retry_token;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

pub async fn qr_login(
    client: &Client,
    session: &SqliteSession,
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
            _ => {
                return Err(AppError::UnexpectedLoginResponse("generating the QR code"));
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

        let result = match client.invoke(&request).await {
            Ok(result) => result,
            Err(error) if error.is("SESSION_PASSWORD_NEEDED") => {
                return enter_password(client).await;
            }
            Err(error) => return Err(error.into()),
        };

        let authorization = match result {
            tl::enums::auth::LoginToken::Success(success) => success.authorization,

            tl::enums::auth::LoginToken::MigrateTo(migrate) => {
                println!("Switching to DC {}...", migrate.dc_id);

                let import = tl::functions::auth::ImportLoginToken {
                    token: migrate.token,
                };

                match client.invoke_in_dc(migrate.dc_id, &import).await {
                    Ok(tl::enums::auth::LoginToken::Success(success)) => {
                        session.set_home_dc_id(migrate.dc_id).await?;
                        success.authorization
                    }
                    Err(error) if error.is("SESSION_PASSWORD_NEEDED") => {
                        session.set_home_dc_id(migrate.dc_id).await?;
                        return enter_password(client).await;
                    }
                    Ok(_) => {
                        return Err(AppError::UnexpectedLoginResponse("importing the QR login"));
                    }
                    Err(error) => return Err(error.into()),
                }
            }

            _ => {
                return Err(AppError::UnexpectedLoginResponse("completing the QR login"));
            }
        };

        match authorization {
            tl::enums::auth::Authorization::Authorization(_) => {
                println!("Successfully authorized!");
                return Ok(());
            }

            tl::enums::auth::Authorization::SignUpRequired(_) => {
                return Err(AppError::RegistrationRequired);
            }
        }
    }
}
