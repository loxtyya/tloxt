use app_core::Telegram;

use crate::app::App;

pub mod app;
pub mod ui;
use opaline::{Theme, builtins::load_by_name};
use std::sync::LazyLock;

static THEME: LazyLock<Theme> = LazyLock::new(|| load_by_name("catppuccin-mocha").unwrap());

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let telegram = Telegram::new().await?;
    let mut app = App::new(telegram);

    let mut terminal = ratatui::init();
    let result = app.run_app(&mut terminal).await;
    ratatui::restore();

    let cache_result = app.telegram.flush_cache().await;
    result?;
    cache_result?;
    Ok(())
}
