use crate::helpers::is_development;
use crate::states::{
    i18n_sidebar, FontSize, FontSizeAction, GlobalStore, LocaleAction, Route, ServerEvent,
    ServerState, ThemeAction,
};
use gpui::{
    div, prelude::*, px, uniform_list, Context, Entity, Pixels, SharedString, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    label::Label,
    list::ListItem,
    menu::DropdownMenu,
    v_flex, ActiveTheme, Icon, IconName, ThemeMode,
};
use tracing::info;

const ICON_PADDING: Pixels = px(8.0);
const ICON_MARGIN: Pixels = px(4.0);
const LABEL_PADDING: Pixels = px(2.0);
const STAR_BUTTON_HEIGHT: f32 = 48.0;
const SETTINGS_BUTTON_HEIGHT: f32 = 44.0;
const SERVER_LIST_ITEM_BORDER_WIDTH: f32 = 3.0;
const SETTINGS_ICON_SIZE: f32 = 18.0;

#[derive(Default)]
struct SidebarState {
    server_names: Vec<(SharedString, SharedString)>,
    server_id: SharedString,
}

pub struct Sidebar {
    state: SidebarState,
    server_state: Entity<ServerState>,
    _subscriptions: Vec<Subscription>,
}

impl Sidebar {
    pub fn new(
        server_state: Entity<ServerState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = vec![];

        subscriptions.push(
            cx.subscribe(&server_state, |this, _server_state, event, cx| {
                match event {
                    ServerEvent::ServerSelected(server_id) => {
                        this.state.server_id = server_id.clone();
                    }
                    ServerEvent::ServerListUpdated => {
                        this.update_server_names(cx);
                    }
                    _ => return,
                }
                cx.notify();
            }),
        );

        let state = server_state.read(cx).clone();
        let server_id = state.server_id().to_string().into();

        let mut this = Self {
            server_state,
            state: SidebarState {
                server_id,
                ..Default::default()
            },
            _subscriptions: subscriptions,
        };

        info!("Creating new sidebar view");
        this.update_server_names(cx);
        this
    }

    fn update_server_names(&mut self, cx: &mut Context<Self>) {
        let mut server_names = vec![(SharedString::default(), SharedString::default())];

        let server_state = self.server_state.read(cx);
        if let Some(servers) = server_state.servers() {
            server_names.extend(
                servers
                    .iter()
                    .map(|server| (server.id.clone().into(), server.name.clone().into())),
            );
        }
        self.state.server_names = server_names;
    }

    fn render_server_list(&self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let servers = self.state.server_names.clone();
        let current_server_id = self.state.server_id.clone();
        let is_match_route = matches!(
            cx.global::<GlobalStore>().read(cx).route(),
            Route::Home | Route::Editor
        );

        let home_label = i18n_sidebar(cx, "home");
        let list_active_color = cx.theme().list_active;
        let list_active_border_color = cx.theme().list_active_border;

        uniform_list(
            "sidebar-mysql-servers",
            servers.len(),
            move |range, _window, _cx| {
                range
                    .map(|index| {
                        let (server_id, server_name) =
                            servers.get(index).cloned().unwrap_or_default();

                        let is_home = server_id.is_empty();
                        let is_current = is_match_route && server_id == current_server_id;

                        let name = if server_name.is_empty() {
                            home_label.clone()
                        } else {
                            server_name.clone()
                        };

                        let view = view.clone();

                        ListItem::new(("sidebar-mysql-server", index))
                            .w_full()
                            .when(is_current, |this| this.bg(list_active_color))
                            .py_4()
                            .border_r(px(SERVER_LIST_ITEM_BORDER_WIDTH))
                            .when(is_current, |this| {
                                this.border_color(list_active_border_color)
                            })
                            .child(
                                v_flex()
                                    .items_center()
                                    .child(Icon::new(IconName::LayoutDashboard))
                                    .child(Label::new(name).text_ellipsis().text_xs()),
                            )
                            .on_click(move |_, _window, cx| {
                                if is_current {
                                    return;
                                }

                                let route = if is_home { Route::Home } else { Route::Editor };

                                view.update(cx, |this, cx| {
                                    cx.update_global::<GlobalStore, ()>(|store, cx| {
                                        store.update(cx, |state, cx| {
                                            state.go_to(route, cx);
                                        });
                                    });

                                    this.server_state.update(cx, |state, cx| {
                                        state.select(server_id.clone(), cx);
                                    });
                                });
                            })
                    })
                    .collect()
            },
        )
        .size_full()
    }

    fn render_settings_button(&self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = cx.global::<GlobalStore>().read(cx);

        let current_action = match store.theme() {
            Some(ThemeMode::Light) => ThemeAction::Light,
            Some(ThemeMode::Dark) => ThemeAction::Dark,
            _ => ThemeAction::System,
        };

        let locale = store.locale();
        let current_locale = match locale {
            "zh" => LocaleAction::Zh,
            _ => LocaleAction::En,
        };
        let current_font_size = store.font_size();

        let btn = Button::new("mysql-gpui-sidebar-setting-btn")
            .ghost()
            .w_full()
            .h(px(SETTINGS_BUTTON_HEIGHT))
            .tooltip(i18n_sidebar(cx, "settings"))
            .child(Icon::new(IconName::Settings).size(px(SETTINGS_ICON_SIZE)))
            .dropdown_menu_with_anchor(gpui::Corner::BottomRight, move |menu, window, cx| {
                let theme_text = i18n_sidebar(cx, "theme");
                let lang_text = i18n_sidebar(cx, "lang");
                let font_size_text = i18n_sidebar(cx, "font_size");

                menu.submenu_with_icon(
                    Some(Icon::new(IconName::Sun).px(ICON_PADDING).mr(ICON_MARGIN)),
                    theme_text,
                    window,
                    cx,
                    move |submenu, _window, _cx| {
                        submenu
                            .menu_element_with_check(
                                current_action == ThemeAction::Light,
                                Box::new(ThemeAction::Light),
                                |_window, cx| {
                                    Label::new(i18n_sidebar(cx, "light"))
                                        .text_xs()
                                        .p(LABEL_PADDING)
                                },
                            )
                            .menu_element_with_check(
                                current_action == ThemeAction::Dark,
                                Box::new(ThemeAction::Dark),
                                |_window, cx| {
                                    Label::new(i18n_sidebar(cx, "dark"))
                                        .text_xs()
                                        .p(LABEL_PADDING)
                                },
                            )
                            .menu_element_with_check(
                                current_action == ThemeAction::System,
                                Box::new(ThemeAction::System),
                                |_window, cx| {
                                    Label::new(i18n_sidebar(cx, "system"))
                                        .text_xs()
                                        .p(LABEL_PADDING)
                                },
                            )
                    },
                )
                .submenu_with_icon(
                    Some(Icon::new(IconName::Globe).px(ICON_PADDING).mr(ICON_MARGIN)),
                    lang_text,
                    window,
                    cx,
                    move |submenu, _window, _cx| {
                        submenu
                            .menu_element_with_check(
                                current_locale == LocaleAction::Zh,
                                Box::new(LocaleAction::Zh),
                                |_window, _cx| Label::new("中文").text_xs().p(LABEL_PADDING),
                            )
                            .menu_element_with_check(
                                current_locale == LocaleAction::En,
                                Box::new(LocaleAction::En),
                                |_window, _cx| Label::new("English").text_xs().p(LABEL_PADDING),
                            )
                    },
                )
                .submenu_with_icon(
                    Some(
                        Icon::new(IconName::ALargeSmall)
                            .px(ICON_PADDING)
                            .mr(ICON_MARGIN),
                    ),
                    font_size_text,
                    window,
                    cx,
                    move |submenu, _window, _cx| {
                        submenu
                            .menu_element_with_check(
                                current_font_size == FontSize::Large,
                                Box::new(FontSizeAction::Large),
                                move |_window, cx| {
                                    let text = i18n_sidebar(cx, "font_size_large");
                                    Label::new(text).text_xs().p(LABEL_PADDING)
                                },
                            )
                            .menu_element_with_check(
                                current_font_size == FontSize::Medium,
                                Box::new(FontSizeAction::Medium),
                                move |_window, cx| {
                                    let text = i18n_sidebar(cx, "font_size_medium");
                                    Label::new(text).text_xs().p(LABEL_PADDING)
                                },
                            )
                            .menu_element_with_check(
                                current_font_size == FontSize::Small,
                                Box::new(FontSizeAction::Small),
                                move |_window, cx| {
                                    let text = i18n_sidebar(cx, "font_size_small");
                                    Label::new(text).text_xs().p(LABEL_PADDING)
                                },
                            )
                    },
                )
            });

        div()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(btn)
    }

    fn render_logo(&self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().border_b_1().border_color(cx.theme().border).child(
            Button::new("github")
                .ghost()
                .h(px(STAR_BUTTON_HEIGHT))
                .w_full()
                .tooltip(i18n_sidebar(cx, "star"))
                .child(
                    v_flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(IconName::Folder))
                        .child(Label::new("MySQL").text_xs()),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.open_url("https://github.com/your-repo/mysql-gpui");
                })),
        )
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let show_settings_button = is_development();

        v_flex()
            .size_full()
            .id("sidebar-container")
            .justify_start()
            .border_r_1()
            .border_color(cx.theme().border)
            .when(show_settings_button, |this| {
                this.child(self.render_logo(window, cx))
            })
            .child(
                div()
                    .flex_1()
                    .size_full()
                    .child(self.render_server_list(window, cx)),
            )
            .when(show_settings_button, |this| {
                this.child(self.render_settings_button(window, cx))
            })
    }
}
