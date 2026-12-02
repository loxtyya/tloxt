use std::rc::Rc;

use app_core::chats::MessageRow;
use opaline::names::styles::{self, UNFOCUSED_BORDER};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    text::Line,
    widgets::{Block, Clear, List, ListItem, Paragraph},
};

use crate::{
    THEME,
    app::{App, AppState},
    ui::extra_graphic::centered_rect,
};

pub(super) fn middle_chunk_chat(frame: &mut Frame, app: &mut App, chunks: &Rc<[Rect]>) {
    // Dialog(30%) | Messages(70%)
    let chunks_hor = Layout::horizontal([Constraint::Percentage(30), Constraint::Percentage(70)])
        .split(chunks[1]);

    // list of dialogs
    let list = List::new(app.chats.clone())
        .highlight_symbol("> ")
        .highlight_style(THEME.style("selected"))
        .block(Block::bordered().style(THEME.style(styles::UNFOCUSED_BORDER)));
    frame.render_stateful_widget(list, chunks_hor[0], &mut app.chosen_chat);

    let dialog = app
        .telegram
        .dialogs
        .get(app.chosen_chat.selected().unwrap())
        .unwrap();

    // messages list, should be in any case
    let list_items = {
        let audio = app.audio_player.lock().unwrap();
        let progress = audio.progress();
        app.messages
            .as_ref()
            .unwrap()
            .iter()
            .map(|message| {
                let mut spans = vec![
                    THEME.span(styles::INFO_STYLE, &message.sender_name),
                    THEME.span(styles::KEYWORD, format!(": {}", message.text)),
                ];
                if let Some((matches_message, label)) = &progress {
                    if message.voice_message && matches_message(message) {
                        spans.insert(1, THEME.span(styles::INFO_STYLE, format!(" {label}")));
                    }
                }
                spans.push(THEME.span(styles::DIMMED, format!(" at {}", message.date)));
                ListItem::new(Line::from(spans))
            })
            .collect::<Vec<_>>()
    };
    let list = List::new(list_items)
        .highlight_symbol("> ")
        .highlight_style(THEME.style("selected"))
        .block(Block::bordered().style(THEME.style(styles::FOCUSED_BORDER)));

    let chunks_chat = Layout::vertical([Constraint::Percentage(10), Constraint::Percentage(90)])
        .split(chunks_hor[1]);

    // name of the chat if format [Name Status]
    let status = match &dialog.status {
        Some(status) => status.to_string(),
        None => "".to_string(),
    };
    let chat_name =
        Paragraph::new(THEME.line(styles::INFO_STYLE, format!("{}{}", dialog.name, status)))
            .block(Block::bordered().style(THEME.style(styles::WARNING_STYLE)));
    frame.render_widget(chat_name, chunks_chat[0]);

    // if it's channel app chould have only messages and no field for writing
    match dialog.is_channel {
        false => {
            let chunks_user_chat =
                Layout::vertical([Constraint::Percentage(90), Constraint::Percentage(10)])
                    .split(chunks_chat[1]);

            frame.render_stateful_widget(
                list,
                chunks_user_chat[0],
                &mut app.chosen_message.unwrap(),
            );

            let mut user_input_block = Block::bordered();
            match app.app_state {
                AppState::Messages => {
                    user_input_block = user_input_block.style(THEME.style(styles::FOCUSED_BORDER))
                }
                AppState::Input | AppState::EditMessage => {
                    user_input_block = user_input_block.style(THEME.style(styles::ACTIVE_SELECTED))
                }
                _ => (),
            };

            let user_input = Paragraph::new(THEME.line(
                styles::CURSOR_LINE,
                match &app.input {
                    Some(input) => input.as_str(),
                    None => "",
                },
            ))
            .block(user_input_block);
            frame.render_widget(user_input, chunks_user_chat[1]);
        }
        true => {
            frame.render_stateful_widget(list, chunks_chat[1], &mut app.chosen_message.unwrap());
        }
    }

    if matches!(app.app_state, AppState::WatchingMessage) {
        // get the selected message
        let message = app
            .messages
            .as_ref()
            .unwrap()
            .get(app.chosen_message.unwrap().selected().unwrap())
            .unwrap();

        watch_task_block(frame, app, message);
    }
}

pub(super) fn middle_chunk_dialogs(frame: &mut Frame, app: &mut App, chunks: &Rc<[Rect]>) {
    // app.chats are listitems vec, creating list from them
    let list = List::new(app.chats.clone())
        .highlight_symbol("> ")
        .highlight_style(THEME.style("selected"))
        .block(Block::bordered().style(THEME.style(styles::FOCUSED_BORDER)));
    frame.render_stateful_widget(list, chunks[1], &mut app.chosen_chat);
}

pub(super) fn watch_task_block(frame: &mut Frame, app: &App, message: &MessageRow) {
    let popup = Block::bordered()
        .title("Message")
        .style(THEME.style(styles::FOCUSED_BORDER));
    let area = centered_rect(90, 85, frame.area());
    let content = popup.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(popup, area);

    let has_caption = !message.text.is_empty() && message.text != "Message type not supported yet";
    let [header, body, caption, help] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(u16::from(has_caption)),
        Constraint::Length(1),
    ])
    .areas(content);

    let sender = Paragraph::new(Line::from(vec![
        THEME.span(styles::INFO_STYLE, &message.sender_name),
        THEME.span(styles::DIMMED, format!("  {}", message.date)),
    ]))
    .centered();
    frame.render_widget(sender, header);

    let caption_text = Paragraph::new(THEME.line(styles::KEYWORD, &message.text))
        .wrap(ratatui::widgets::Wrap { trim: true });
    if app.draw_media_preview(frame, body) {
        frame.render_widget(caption_text, caption);
    } else {
        frame.render_widget(caption_text, body);
    }

    frame.render_widget(
        Paragraph::new(THEME.line(
            styles::WARNING_STYLE,
            "Esc / q  Close   w  Download   d  Delete",
        ))
        .centered(),
        help,
    );
}

pub(super) fn middle_chunk_search(frame: &mut Frame<'_>, app: &mut App, _chunks: &[Rect]) {
    let popup_block = Block::bordered()
        .title("Wathicng message")
        .style(THEME.style(styles::FOCUSED_BORDER));

    let area = centered_rect(60, 25, frame.area());
    frame.render_widget(Clear, area);
    frame.render_widget(popup_block, area);

    let chunks =
        Layout::vertical([Constraint::Percentage(30), Constraint::Percentage(70)]).split(area);

    let tittle_text = Paragraph::new(THEME.line(styles::INFO_STYLE, "Searching"))
        .block(Block::bordered().style(THEME.style(UNFOCUSED_BORDER)));

    let text = match app.input.as_ref() {
        Some(input) => input.as_str(),
        None => "",
    };
    let text = Paragraph::new(THEME.line(styles::KEYWORD, text))
        .block(Block::bordered().style(THEME.style(styles::FOCUSED_BORDER)));

    frame.render_widget(tittle_text, chunks[0]);
    frame.render_widget(text, chunks[1]);
}
