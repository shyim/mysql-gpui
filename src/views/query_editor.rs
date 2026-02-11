use crate::connection::QueryResult;
use crate::states::{i18n_query, run_query, ServerEvent, ServerState};
use gpui::{div, prelude::*, px, Context, Entity, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputState},
    label::Label,
    v_flex, ActiveTheme, Colorize, Disableable, Icon, IconName, StyledExt,
};

pub struct QueryEditor {
    server_state: Entity<ServerState>,
    query_input: Entity<InputState>,
    result: Option<QueryResult>,
    error: Option<String>,
    is_executing: bool,
    _subscriptions: Vec<Subscription>,
}

impl QueryEditor {
    pub fn new(
        server_state: Entity<ServerState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("SELECT * FROM table_name LIMIT 100")
        });

        let mut subscriptions = vec![];

        subscriptions.push(cx.subscribe(&server_state, |this, _state, event, cx| {
            match event {
                ServerEvent::QueryExecuted(result) => {
                    this.result = Some(result.clone());
                    this.error = None;
                    this.is_executing = false;
                }
                ServerEvent::QueryFailed(error) => {
                    this.error = Some(error.clone());
                    this.result = None;
                    this.is_executing = false;
                }
                _ => return,
            }
            cx.notify();
        }));

        Self {
            server_state,
            query_input,
            result: None,
            error: None,
            is_executing: false,
            _subscriptions: subscriptions,
        }
    }

    fn execute_query(&mut self, cx: &mut Context<Self>) {
        let query = self.query_input.read(cx).value().to_string();
        if query.trim().is_empty() {
            return;
        }

        self.is_executing = true;
        self.error = None;
        self.result = None;
        cx.notify();

        self.server_state.update(cx, |state, cx| {
            run_query(state, query, cx);
        });
    }

    fn render_toolbar(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(Label::new(i18n_query(cx, "title")).font_semibold())
            .child(
                h_flex().gap_2().child(
                    Button::new("execute-query")
                        .primary()
                        .icon(IconName::ArrowRight)
                        .label(i18n_query(cx, "execute"))
                        .when(self.is_executing, |btn| btn.disabled(true))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.execute_query(cx);
                        })),
                ),
            )
    }

    fn render_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .p_2()
            .child(Input::new(&self.query_input).w_full())
    }

    fn render_results(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div().id("query-results").flex_1().overflow_scroll().p_2();

        if self.is_executing {
            content = content.child(
                v_flex()
                    .items_center()
                    .justify_center()
                    .size_full()
                    .child(Label::new(i18n_query(cx, "executing"))),
            );
        } else if let Some(error) = &self.error {
            content = content.child(
                v_flex()
                    .p_4()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Icon::new(IconName::CircleX).text_color(cx.theme().danger))
                            .child(
                                Label::new(i18n_query(cx, "error"))
                                    .font_semibold()
                                    .text_color(cx.theme().danger),
                            ),
                    )
                    .child(
                        Label::new(error.clone())
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                    ),
            );
        } else if let Some(result) = &self.result {
            if result.columns.is_empty() {
                content = content.child(
                    v_flex()
                        .p_4()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Icon::new(IconName::CircleCheck).text_color(cx.theme().success),
                                )
                                .child(Label::new(i18n_query(cx, "success")).font_semibold()),
                        )
                        .child(
                            Label::new(format!(
                                "{} {} ({}ms)",
                                result.affected_rows,
                                i18n_query(cx, "rows_affected"),
                                result.execution_time_ms
                            ))
                            .text_sm(),
                        ),
                );
            } else {
                let header_bg = if cx.theme().is_dark() {
                    cx.theme().background.lighten(0.5)
                } else {
                    cx.theme().background.darken(0.03)
                };

                content = content.child(
                    v_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            Label::new(format!(
                                "{} {} ({}ms)",
                                result.rows.len(),
                                i18n_query(cx, "rows_returned"),
                                result.execution_time_ms
                            ))
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .w_full()
                                .border_1()
                                .border_color(cx.theme().border)
                                .rounded_md()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex()
                                        .bg(header_bg)
                                        .border_b_1()
                                        .border_color(cx.theme().border)
                                        .children(result.columns.iter().map(|col| {
                                            div()
                                                .flex_1()
                                                .min_w(px(100.0))
                                                .px_2()
                                                .py_1()
                                                .border_r_1()
                                                .border_color(cx.theme().border)
                                                .child(
                                                    Label::new(col.clone())
                                                        .text_sm()
                                                        .font_semibold(),
                                                )
                                        })),
                                )
                                .children(result.rows.iter().enumerate().map(|(i, row)| {
                                    let row_bg = if i % 2 == 0 {
                                        cx.theme().background
                                    } else {
                                        header_bg
                                    };
                                    div()
                                        .flex()
                                        .bg(row_bg)
                                        .when(i < result.rows.len() - 1, |this| {
                                            this.border_b_1().border_color(cx.theme().border)
                                        })
                                        .children(row.iter().map(|cell| {
                                            div()
                                                .flex_1()
                                                .min_w(px(100.0))
                                                .px_2()
                                                .py_1()
                                                .border_r_1()
                                                .border_color(cx.theme().border)
                                                .child(
                                                    Label::new(cell.clone())
                                                        .text_sm()
                                                        .text_ellipsis()
                                                        .when(cell == "NULL", |this| {
                                                            this.text_color(
                                                                cx.theme().muted_foreground,
                                                            )
                                                        }),
                                                )
                                        }))
                                })),
                        ),
                );
            }
        } else {
            content = content.child(
                v_flex()
                    .items_center()
                    .justify_center()
                    .size_full()
                    .gap_2()
                    .child(
                        Icon::new(IconName::SquareTerminal)
                            .size(px(32.0))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        Label::new(i18n_query(cx, "placeholder"))
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                    ),
            );
        }

        content
    }
}

impl Render for QueryEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .child(self.render_toolbar(window, cx))
            .child(self.render_input(window, cx))
            .child(self.render_results(window, cx))
    }
}
