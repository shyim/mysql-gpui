use gpui::{div, prelude::*, px, Context, Window};
use gpui_component::{label::Label, ActiveTheme};

pub struct TitleBar {}

impl TitleBar {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {}
    }
}

impl Render for TitleBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("title-bar")
            .w_full()
            .h(px(38.0))
            .flex()
            .items_center()
            .justify_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(Label::new("MySQL GPUI").text_sm())
    }
}
