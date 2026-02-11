use crate::states::{connect_to_server, i18n_database, ServerEvent, ServerState};
use gpui::{div, prelude::*, px, Context, Entity, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    label::Label,
    v_flex, ActiveTheme, Icon, IconName, StyledExt,
};

pub struct DatabaseTree {
    server_state: Entity<ServerState>,
    selected_table: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl DatabaseTree {
    fn display_table_type(raw: &str) -> String {
        match raw {
            "BASE TABLE" => "Table".to_string(),
            "VIEW" => "View".to_string(),
            _ => raw.to_string(),
        }
    }

    pub fn new(
        server_state: Entity<ServerState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = vec![];

        subscriptions.push(cx.subscribe(&server_state, |this, _state, event, cx| {
            match event {
                ServerEvent::ServerSelected(server_id) => {
                    this.selected_table = None;
                    // Auto-connect when a server is selected (not Home)
                    if !server_id.is_empty() {
                        this.connect(cx);
                    }
                }
                ServerEvent::ConnectionEstablished(_) => {
                    // Tables loaded, refresh
                }
                ServerEvent::TablesLoaded(_, _) => {
                    // Refresh the view
                }
                _ => return,
            }
            cx.notify();
        }));

        Self {
            server_state,
            selected_table: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn connect(&self, cx: &mut Context<Self>) {
        self.server_state.update(cx, |state, cx| {
            connect_to_server(state, cx);
        });
    }

    fn select_table(&mut self, table: String, cx: &mut Context<Self>) {
        self.selected_table = Some(table.clone());
        self.server_state.update(cx, |state, cx| {
            state.select_table(table, cx);
        });
        cx.notify();
    }

    fn render_table_list(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tables = self.server_state.read(cx).tables().to_vec();
        let list_active_color = cx.theme().list_active;

        v_flex()
            .w_full()
            .children(tables.iter().enumerate().map(|(table_index, table)| {
                let table_name = table.name.clone();
                let table_name_for_click = table_name.clone();
                let is_selected = self.selected_table.as_ref() == Some(&table_name);

                div()
                    .id(("table-item", table_index))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(is_selected, |this| this.bg(list_active_color))
                    .hover(|this| this.bg(cx.theme().list_active))
                    .child(Icon::new(IconName::File).size(px(14.0)))
                    .child(Label::new(table_name).text_sm().flex_1().text_ellipsis())
                    .child(
                        Label::new(Self::display_table_type(&table.table_type))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_table(table_name_for_click.clone(), cx);
                    }))
            }))
    }

    fn render_empty_state(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .items_center()
            .justify_center()
            .size_full()
            .gap_2()
            .child(
                Icon::new(IconName::Folder)
                    .size(px(48.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                Label::new(i18n_database(cx, "no_connection"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                Button::new("connect-btn")
                    .label(i18n_database(cx, "connect"))
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.connect(cx);
                    })),
            )
    }

    fn render_connecting(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .items_center()
            .justify_center()
            .size_full()
            .gap_2()
            .child(Label::new(i18n_database(cx, "connecting")).text_sm())
    }

    fn render_no_tables(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .items_center()
            .justify_center()
            .size_full()
            .gap_2()
            .child(
                Icon::new(IconName::File)
                    .size(px(48.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                Label::new(i18n_database(cx, "no_tables"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
    }
}

impl Render for DatabaseTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.server_state.read(cx);
        let is_connecting = state.is_connecting();
        let tables = state.tables().to_vec();
        let has_database = state.current_database().is_some();
        let database_name = state.current_database().cloned().unwrap_or_default();

        div()
            .size_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Label::new(if database_name.is_empty() {
                            i18n_database(cx, "tables")
                        } else {
                            database_name.into()
                        })
                        .text_sm()
                        .font_semibold(),
                    ),
            )
            .child(
                div()
                    .id("table-tree-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_1()
                    .when(is_connecting, |this| {
                        this.child(self.render_connecting(window, cx))
                    })
                    .when(!is_connecting && !has_database, |this| {
                        this.child(self.render_empty_state(window, cx))
                    })
                    .when(
                        !is_connecting && has_database && tables.is_empty(),
                        |this| this.child(self.render_no_tables(window, cx)),
                    )
                    .when(
                        !is_connecting && has_database && !tables.is_empty(),
                        |this| this.child(self.render_table_list(window, cx)),
                    ),
            )
    }
}
