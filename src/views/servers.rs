use crate::connection::MySqlServer;
use crate::constants::DEFAULT_MYSQL_PORT;
use crate::helpers::{is_windows, validate_common_string, validate_host, validate_long_string};
use crate::states::{i18n_common, i18n_servers, GlobalStore, Route, ServerState};
use gpui::{div, prelude::*, px, App, Entity, SharedString, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    form::{field, v_form},
    input::{Input, InputEvent, InputState, NumberInput, NumberInputEvent, StepAction},
    label::Label,
    scroll::ScrollableElement,
    ActiveTheme, Colorize, Icon, IconName, StyledExt, WindowExt,
};
use std::{cell::Cell, rc::Rc};
use tracing::info;
use url::Url;

const VIEWPORT_BREAKPOINT_SMALL: f32 = 800.0;
const VIEWPORT_BREAKPOINT_MEDIUM: f32 = 1200.0;
const THEME_LIGHTEN_AMOUNT_DARK: f32 = 1.0;
const THEME_DARKEN_AMOUNT_LIGHT: f32 = 0.02;

#[derive(Debug, Clone, Default)]
struct MySqlUrl {
    host: String,
    port: Option<u16>,
    username: String,
    password: Option<String>,
    database: Option<String>,
}

fn parse_url(host: SharedString) -> MySqlUrl {
    let input_to_parse = if host.contains("://") {
        host.to_string()
    } else {
        format!("mysql://{host}")
    };

    if let Ok(u) = Url::parse(input_to_parse.as_str()) {
        let host = u.host_str().unwrap_or("");
        let port = u.port();
        let database = u.path().trim_start_matches('/');
        MySqlUrl {
            host: host.to_string(),
            port,
            username: u.username().to_string(),
            password: u.password().map(|p| p.to_string()),
            database: if database.is_empty() {
                None
            } else {
                Some(database.to_string())
            },
        }
    } else {
        MySqlUrl {
            host: host.to_string(),
            ..Default::default()
        }
    }
}

pub struct Servers {
    server_state: Entity<ServerState>,
    name_state: Entity<InputState>,
    host_state: Entity<InputState>,
    port_state: Entity<InputState>,
    username_state: Entity<InputState>,
    password_state: Entity<InputState>,
    database_state: Entity<InputState>,
    description_state: Entity<InputState>,
    server_use_ssl: Rc<Cell<bool>>,
    server_id: String,
    _subscriptions: Vec<Subscription>,
}

impl Servers {
    pub fn new(
        server_state: Entity<ServerState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_state = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n_common(cx, "name_placeholder"))
                .validate(|s, _cx| validate_common_string(s))
        });
        let host_state = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n_common(cx, "host_placeholder"))
                .validate(|s, _cx| validate_host(s))
        });
        let port_state = cx
            .new(|cx| InputState::new(window, cx).placeholder(i18n_common(cx, "port_placeholder")));
        let username_state = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n_common(cx, "username_placeholder"))
                .validate(|s, _cx| validate_common_string(s))
        });
        let password_state = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n_common(cx, "password_placeholder"))
                .validate(|s, _cx| validate_common_string(s))
                .masked(true)
        });
        let database_state = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n_common(cx, "database_placeholder"))
                .validate(|s, _cx| validate_common_string(s))
        });
        let description_state = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n_common(cx, "description_placeholder"))
                .validate(|s, _cx| validate_long_string(s))
        });

        let port_state_clone = port_state.clone();
        let username_state_clone = username_state.clone();
        let password_state_clone = password_state.clone();
        let database_state_clone = database_state.clone();
        let mut subscriptions = vec![];

        subscriptions.push(cx.subscribe_in(
            &host_state,
            window,
            move |_view, state, event, window, cx| {
                if let InputEvent::Blur = event {
                    let host = state.read(cx).value();
                    let info = parse_url(host.clone());
                    if info.host != host {
                        state.update(cx, |state, cx| {
                            state.set_value(info.host, window, cx);
                        });
                        if let Some(port) = info.port {
                            port_state_clone.update(cx, |state, cx| {
                                state.set_value(port.to_string(), window, cx);
                            });
                        }
                        if !info.username.is_empty() {
                            username_state_clone.update(cx, |state, cx| {
                                state.set_value(info.username, window, cx);
                            });
                        }
                        if let Some(password) = info.password {
                            password_state_clone.update(cx, |state, cx| {
                                state.set_value(password, window, cx);
                            });
                        }
                        if let Some(database) = info.database {
                            database_state_clone.update(cx, |state, cx| {
                                state.set_value(database, window, cx);
                            });
                        }
                    }
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &port_state,
            window,
            |_view, state, event, window, cx| {
                let NumberInputEvent::Step(action) = event;

                let Ok(current_val) = state.read(cx).value().parse::<u16>() else {
                    return;
                };

                let new_val = match action {
                    StepAction::Increment => current_val.saturating_add(1),
                    StepAction::Decrement => current_val.saturating_sub(1),
                };

                if new_val != current_val {
                    state.update(cx, |input, cx| {
                        input.set_value(new_val.to_string(), window, cx);
                    });
                }
            },
        ));

        info!("Creating new servers view");

        Self {
            server_state,
            name_state,
            host_state,
            port_state,
            username_state,
            password_state,
            database_state,
            description_state,
            server_use_ssl: Rc::new(Cell::new(false)),
            server_id: String::new(),
            _subscriptions: subscriptions,
        }
    }

    fn fill_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>, server: &MySqlServer) {
        self.server_id = server.id.clone();

        self.name_state.update(cx, |state, cx| {
            state.set_value(server.name.clone(), window, cx);
        });
        self.host_state.update(cx, |state, cx| {
            state.set_value(server.host.clone(), window, cx);
        });
        self.username_state.update(cx, |state, cx| {
            state.set_value(server.username.clone().unwrap_or_default(), window, cx);
        });

        let port = if server.port != 0 {
            server.port.to_string()
        } else {
            String::new()
        };
        self.port_state.update(cx, |state, cx| {
            state.set_value(port, window, cx);
        });

        self.password_state.update(cx, |state, cx| {
            state.set_value(server.password.clone().unwrap_or_default(), window, cx);
        });
        self.database_state.update(cx, |state, cx| {
            state.set_value(server.database.clone().unwrap_or_default(), window, cx);
        });
        self.description_state.update(cx, |state, cx| {
            state.set_value(server.description.clone().unwrap_or_default(), window, cx);
        });
        self.server_use_ssl.set(server.use_ssl.unwrap_or(false));
    }

    fn remove_server(&mut self, window: &mut Window, cx: &mut Context<Self>, server_id: &str) {
        let mut server = "--".to_string();
        if let Some(servers) = self.server_state.read(cx).servers() {
            if let Some(found) = servers.iter().find(|item| item.id == server_id) {
                server = found.name.clone();
            }
        }

        let server_state = self.server_state.clone();
        let server_id = server_id.to_string();
        window.open_dialog(cx, move |dialog, _, cx| {
            let message = format!("Are you sure you want to remove '{}'?", server);
            let server_state = server_state.clone();
            let server_id = server_id.clone();

            dialog
                .confirm()
                .title(i18n_servers(cx, "remove_server_title"))
                .child(message)
                .on_ok(move |_, window, cx| {
                    server_state.update(cx, |state, cx| {
                        state.remove_server(&server_id, cx);
                    });
                    window.close_dialog(cx);
                    true
                })
        });
    }

    fn add_or_update_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let server_state = self.server_state.clone();
        let name_state = self.name_state.clone();
        let host_state = self.host_state.clone();
        let port_state = self.port_state.clone();
        let username_state = self.username_state.clone();
        let password_state = self.password_state.clone();
        let database_state = self.database_state.clone();
        let description_state = self.description_state.clone();
        let server_id = self.server_id.clone();
        let is_new = server_id.is_empty();
        let server_use_ssl = self.server_use_ssl.clone();
        let server_use_ssl_for_submit = server_use_ssl.clone();

        let name_state_clone = name_state.clone();
        let host_state_clone = host_state.clone();
        let port_state_clone = port_state.clone();
        let username_state_clone = username_state.clone();
        let password_state_clone = password_state.clone();
        let database_state_clone = database_state.clone();
        let description_state_clone = description_state.clone();
        let server_state_clone = server_state.clone();
        let server_id_clone = server_id.clone();

        let handle_submit = Rc::new(move |window: &mut Window, cx: &mut App| {
            let name = name_state_clone.read(cx).value();
            let host = host_state_clone.read(cx).value();
            let port = port_state_clone
                .read(cx)
                .value()
                .parse::<u16>()
                .unwrap_or(DEFAULT_MYSQL_PORT);

            let database_val = database_state_clone.read(cx).value();
            if name.is_empty() || host.is_empty() || database_val.is_empty() {
                return false;
            }

            let password_val = password_state_clone.read(cx).value();
            let password = if password_val.is_empty() {
                None
            } else {
                Some(password_val.to_string())
            };

            let username_val = username_state_clone.read(cx).value();
            let username = if username_val.is_empty() {
                None
            } else {
                Some(username_val.to_string())
            };

            let database = Some(database_val.to_string());

            let desc_val = description_state_clone.read(cx).value();
            let description = if desc_val.is_empty() {
                None
            } else {
                Some(desc_val.to_string())
            };

            let use_ssl = if server_use_ssl_for_submit.get() {
                Some(true)
            } else {
                None
            };

            server_state_clone.update(cx, |state, cx| {
                state.update_or_insert_server(
                    MySqlServer {
                        id: server_id_clone.clone(),
                        name: name.to_string(),
                        host: host.to_string(),
                        port,
                        username,
                        password,
                        database,
                        description,
                        use_ssl,
                        ..Default::default()
                    },
                    cx,
                );
            });

            window.close_dialog(cx);
            true
        });

        let focus_handle_done = Cell::new(false);
        window.open_dialog(cx, move |dialog, window, cx| {
            let title = if is_new {
                i18n_servers(cx, "add_server_title")
            } else {
                i18n_servers(cx, "update_server_title")
            };
            let max_h = (window.bounds().size.height - px(300.0)).min(px(500.0));

            let name_label = i18n_common(cx, "name");
            let host_label = i18n_common(cx, "host");
            let port_label = i18n_common(cx, "port");
            let username_label = i18n_common(cx, "username");
            let password_label = i18n_common(cx, "password");
            let database_label = i18n_common(cx, "database");
            let description_label = i18n_common(cx, "description");
            let ssl_label = i18n_common(cx, "ssl");
            let ssl_check_label = i18n_common(cx, "ssl_check_label");

            dialog
                .title(title)
                .overlay(true)
                .child({
                    if !focus_handle_done.get() {
                        name_state.clone().update(cx, |this, cx| {
                            this.focus(window, cx);
                        });
                        focus_handle_done.set(true);
                    }

                    div()
                        .id("servers-scrollable-container")
                        .max_h(max_h)
                        .child(
                            v_form()
                                .child(
                                    field()
                                        .required(true)
                                        .label(name_label)
                                        .child(Input::new(&name_state)),
                                )
                                .child(
                                    field()
                                        .required(true)
                                        .label(host_label)
                                        .child(Input::new(&host_state)),
                                )
                                .child(
                                    field()
                                        .label(port_label)
                                        .child(NumberInput::new(&port_state)),
                                )
                                .child(
                                    field()
                                        .label(username_label)
                                        .child(Input::new(&username_state)),
                                )
                                .child(
                                    field()
                                        .label(password_label)
                                        .child(Input::new(&password_state).mask_toggle()),
                                )
                                .child(
                                    field()
                                        .required(true)
                                        .label(database_label)
                                        .child(Input::new(&database_state)),
                                )
                                .child(
                                    field()
                                        .label(description_label)
                                        .child(Input::new(&description_state)),
                                )
                                .child(field().label(ssl_label).child({
                                    let server_use_ssl = server_use_ssl.clone();
                                    Checkbox::new("mysql-server-ssl")
                                        .label(ssl_check_label)
                                        .checked(server_use_ssl.get())
                                        .on_click(move |checked, _, cx| {
                                            server_use_ssl.set(*checked);
                                            cx.stop_propagation();
                                        })
                                })),
                        )
                        .overflow_y_scrollbar()
                })
                .on_ok({
                    let handle = handle_submit.clone();
                    move |_, window, cx| handle(window, cx)
                })
                .footer({
                    let handle = handle_submit.clone();
                    move |_, _, _, cx| {
                        let submit_label = i18n_common(cx, "submit");
                        let cancel_label = i18n_common(cx, "cancel");

                        let mut buttons = vec![
                            Button::new("cancel")
                                .label(cancel_label)
                                .on_click(|_, window, cx| {
                                    window.close_dialog(cx);
                                }),
                            Button::new("ok").primary().label(submit_label).on_click({
                                let handle = handle.clone();
                                move |_, window, cx| {
                                    handle.clone()(window, cx);
                                }
                            }),
                        ];

                        if is_windows() {
                            buttons.reverse();
                        }
                        buttons
                    }
                })
        });
    }
}

impl Render for Servers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width;

        let cols = match width {
            width if width < px(VIEWPORT_BREAKPOINT_SMALL) => 1,
            width if width < px(VIEWPORT_BREAKPOINT_MEDIUM) => 2,
            _ => 3,
        };

        let bg = if cx.theme().is_dark() {
            cx.theme().background.lighten(THEME_LIGHTEN_AMOUNT_DARK)
        } else {
            cx.theme().background.darken(THEME_DARKEN_AMOUNT_LIGHT)
        };

        let update_tooltip = i18n_servers(cx, "update_tooltip");
        let remove_tooltip = i18n_servers(cx, "remove_tooltip");

        let children: Vec<_> = self
            .server_state
            .read(cx)
            .servers()
            .unwrap_or(&vec![])
            .iter()
            .enumerate()
            .map(|(index, server)| {
                let select_server_id = server.id.clone();
                let update_server = server.clone();
                let remove_server_id = server.id.clone();
                let description = server.description.as_deref().unwrap_or_default();
                let title = format!("{} ({}:{})", server.name, server.host, server.port);

                let handle_select_server = cx.listener(move |this, _, _, cx| {
                    let select_server_id = select_server_id.clone();

                    this.server_state.update(cx, |state, cx| {
                        state.select(select_server_id.into(), cx);
                    });

                    cx.update_global::<GlobalStore, ()>(|store, cx| {
                        store.update(cx, |state, cx| {
                            state.go_to(Route::Editor, cx);
                        });
                    });
                });

                div()
                    .id(("servers-card", index))
                    .p_4()
                    .rounded_lg()
                    .bg(bg)
                    .border_1()
                    .border_color(cx.theme().border)
                    .cursor_pointer()
                    .hover(|this| this.border_color(cx.theme().primary))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Icon::new(IconName::Folder).size(px(24.0)))
                            .child(
                                div()
                                    .flex_1()
                                    .child(Label::new(title).text_sm().font_semibold())
                                    .when(!description.is_empty(), |this| {
                                        this.child(
                                            Label::new(description.to_string())
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .child(
                                        Button::new(("servers-edit", index))
                                            .ghost()
                                            .icon(IconName::Settings)
                                            .tooltip(update_tooltip.clone())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.fill_inputs(window, cx, &update_server);
                                                this.add_or_update_server(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new(("servers-delete", index))
                                            .ghost()
                                            .icon(IconName::Delete)
                                            .tooltip(remove_tooltip.clone())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.remove_server(window, cx, &remove_server_id);
                                            })),
                                    ),
                            ),
                    )
                    .on_click(handle_select_server)
            })
            .collect();

        div()
            .id("servers-list")
            .p_4()
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .grid()
                    .grid_cols(cols)
                    .gap_4()
                    .w_full()
                    .children(children)
                    .child(
                        div()
                            .id("servers-card-add")
                            .p_4()
                            .rounded_lg()
                            .bg(bg)
                            .border_1()
                            .border_dashed()
                            .border_color(cx.theme().border)
                            .cursor_pointer()
                            .hover(|this| this.border_color(cx.theme().primary))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap_2()
                                    .py_4()
                                    .child(
                                        Icon::new(IconName::Plus)
                                            .size(px(32.0))
                                            .text_color(cx.theme().muted_foreground),
                                    )
                                    .child(
                                        Label::new(i18n_servers(cx, "add_server_title"))
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground),
                                    ),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.fill_inputs(window, cx, &MySqlServer::default());
                                this.add_or_update_server(window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }
}
