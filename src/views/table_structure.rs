use crate::connection::{ColumnInfo, IndexInfo};
use crate::states::{i18n_table, load_columns, ServerEvent, ServerState};
use gpui::{div, prelude::*, px, Context, Entity, Subscription, Window};
use gpui_component::{
    h_flex,
    label::Label,
    tab::{Tab, TabBar},
    v_flex, ActiveTheme, Colorize, Icon, IconName, StyledExt,
};

pub struct TableStructure {
    server_state: Entity<ServerState>,
    current_database: Option<String>,
    current_table: Option<String>,
    columns: Vec<ColumnInfo>,
    indexes: Vec<IndexInfo>,
    selected_tab: usize,
    _subscriptions: Vec<Subscription>,
}

impl TableStructure {
    pub fn new(
        server_state: Entity<ServerState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = vec![];

        subscriptions.push(cx.subscribe(&server_state, |this, _state, event, cx| {
            match event {
                ServerEvent::ColumnsLoaded(database, table, columns) => {
                    if this.current_database.as_ref() == Some(database)
                        && this.current_table.as_ref() == Some(table)
                    {
                        this.columns = columns.clone();
                    }
                }
                ServerEvent::IndexesLoaded(database, table, indexes) => {
                    if this.current_database.as_ref() == Some(database)
                        && this.current_table.as_ref() == Some(table)
                    {
                        this.indexes = indexes.clone();
                    }
                }
                _ => return,
            }
            cx.notify();
        }));

        Self {
            server_state,
            current_database: None,
            current_table: None,
            columns: vec![],
            indexes: vec![],
            selected_tab: 0,
            _subscriptions: subscriptions,
        }
    }

    pub fn load_structure(&mut self, database: String, table: String, cx: &mut Context<Self>) {
        self.current_database = Some(database.clone());
        self.current_table = Some(table.clone());
        self.columns.clear();
        self.indexes.clear();
        cx.notify();

        self.server_state.update(cx, |state, cx| {
            load_columns(state, database, table, cx);
        });
    }

    fn render_columns(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header_bg = if cx.theme().is_dark() {
            cx.theme().background.lighten(0.5)
        } else {
            cx.theme().background.darken(0.03)
        };

        if self.columns.is_empty() {
            return v_flex()
                .items_center()
                .justify_center()
                .size_full()
                .child(
                    Label::new(i18n_table(cx, "no_columns"))
                        .text_color(cx.theme().muted_foreground),
                )
                .into_any_element();
        }

        div()
            .id("columns-scroll")
            .w_full()
            .overflow_scroll()
            .child(
                div()
                    .min_w_full()
                    .child(
                        div()
                            .flex()
                            .bg(header_bg)
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new("Column").text_sm().font_semibold()),
                            )
                            .child(
                                div()
                                    .w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new("Type").text_sm().font_semibold()),
                            )
                            .child(
                                div()
                                    .w(px(80.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new("Nullable").text_sm().font_semibold()),
                            )
                            .child(
                                div()
                                    .w(px(80.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new("Key").text_sm().font_semibold()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .px_2()
                                    .py_1()
                                    .child(Label::new("Extra").text_sm().font_semibold()),
                            ),
                    )
                    .children(self.columns.iter().enumerate().map(|(i, col)| {
                        let row_bg = if i % 2 == 0 {
                            cx.theme().background
                        } else {
                            header_bg
                        };

                        let key_icon = match col.column_key.as_str() {
                            "PRI" => Some(IconName::Asterisk),
                            "UNI" => Some(IconName::Check),
                            "MUL" => Some(IconName::ArrowRight),
                            _ => None,
                        };

                        div()
                            .flex()
                            .bg(row_bg)
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .when_some(key_icon, |this, icon| {
                                                this.child(
                                                    Icon::new(icon)
                                                        .size(px(12.0))
                                                        .text_color(cx.theme().warning),
                                                )
                                            })
                                            .child(Label::new(col.name.clone()).text_sm()),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(
                                        Label::new(col.column_type.clone())
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(80.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(
                                        Label::new(if col.is_nullable { "YES" } else { "NO" })
                                            .text_sm()
                                            .text_color(if col.is_nullable {
                                                cx.theme().muted_foreground
                                            } else {
                                                cx.theme().foreground
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(80.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new(col.column_key.clone()).text_sm()),
                            )
                            .child(
                                div().flex_1().px_2().py_1().child(
                                    Label::new(col.extra.clone())
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground),
                                ),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_indexes(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header_bg = if cx.theme().is_dark() {
            cx.theme().background.lighten(0.5)
        } else {
            cx.theme().background.darken(0.03)
        };

        if self.indexes.is_empty() {
            return v_flex()
                .items_center()
                .justify_center()
                .size_full()
                .child(
                    Label::new(i18n_table(cx, "no_indexes"))
                        .text_color(cx.theme().muted_foreground),
                )
                .into_any_element();
        }

        div()
            .id("indexes-scroll")
            .w_full()
            .overflow_scroll()
            .child(
                div()
                    .min_w_full()
                    .child(
                        div()
                            .flex()
                            .bg(header_bg)
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new("Index Name").text_sm().font_semibold()),
                            )
                            .child(
                                div()
                                    .w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new("Column").text_sm().font_semibold()),
                            )
                            .child(
                                div()
                                    .w(px(100.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new("Unique").text_sm().font_semibold()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .px_2()
                                    .py_1()
                                    .child(Label::new("Type").text_sm().font_semibold()),
                            ),
                    )
                    .children(self.indexes.iter().enumerate().map(|(i, idx)| {
                        let row_bg = if i % 2 == 0 {
                            cx.theme().background
                        } else {
                            header_bg
                        };

                        div()
                            .flex()
                            .bg(row_bg)
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new(idx.name.clone()).text_sm()),
                            )
                            .child(
                                div()
                                    .w(px(150.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(Label::new(idx.column_name.clone()).text_sm()),
                            )
                            .child(
                                div()
                                    .w(px(100.0))
                                    .px_2()
                                    .py_1()
                                    .border_r_1()
                                    .border_color(cx.theme().border)
                                    .child(
                                        Label::new(if idx.non_unique { "NO" } else { "YES" })
                                            .text_sm()
                                            .when(!idx.non_unique, |this| {
                                                this.text_color(cx.theme().success)
                                            }),
                                    ),
                            )
                            .child(
                                div().flex_1().px_2().py_1().child(
                                    Label::new(idx.index_type.clone())
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground),
                                ),
                            )
                    })),
            )
            .into_any_element()
    }
}

impl Render for TableStructure {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let table_name = self.current_table.as_deref().unwrap_or("-");

        v_flex()
            .size_full()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .px_2()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(IconName::File).size(px(16.0)))
                            .child(
                                Label::new(format!("{} - Structure", table_name)).font_semibold(),
                            ),
                    ),
            )
            .child(
                TabBar::new("structure-tabs")
                    .px_2()
                    .selected_index(self.selected_tab)
                    .on_click(cx.listener(|this, selected_index, _, cx| {
                        this.selected_tab = *selected_index;
                        cx.notify();
                    }))
                    .child(Tab::new().label(i18n_table(cx, "columns")))
                    .child(Tab::new().label(i18n_table(cx, "indexes"))),
            )
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .p_2()
                    .when(self.selected_tab == 0, |this| {
                        this.child(self.render_columns(window, cx))
                    })
                    .when(self.selected_tab == 1, |this| {
                        this.child(self.render_indexes(window, cx))
                    }),
            )
    }
}
