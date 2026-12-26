//! Private moderator view for special-question preparation.
use super::{App, Message};
use iced::widget::{Column, container, scrollable, text};
use iced::{Element, Length};

pub fn setup(app: &App) -> Element<'_, Message> {
    let host = &app.host;
    let session = host
        .special_session()
        .expect("special setup requires a session");
    let body = Column::new()
        .spacing(18)
        .push(text(session.title()).size(36))
        .push(text(session.setup_text(host.players())).size(24))
        .push(text("Press NEXT to show the question.").size(18));
    container(scrollable(body))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}
