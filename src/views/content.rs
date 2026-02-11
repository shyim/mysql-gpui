use super::table_data::TableDataEvent;
use crate::states::{
    GlobalStore, NotificationAction, NotificationCategory, Route, ServerEvent, ServerState,
};
use crate::views::{DatabaseTree, QueryEditor, Servers, TableData, TableStructure};
use gpui::{
    div, prelude::*, px, Context, Entity, Focusable, MouseButton, SharedString, Subscription,
    Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    resizable::{h_resizable, resizable_panel, ResizableState},
    tab::{Tab, TabBar},
    ActiveTheme, IconName, Sizable,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SubTab {
    Data,
    Structure,
}

struct OpenTable {
    database: String,
    table: String,
    table_data: Entity<TableData>,
    table_structure: Entity<TableStructure>,
    sub_tab: SubTab,
    _subscriptions: Vec<Subscription>,
}

pub struct Content {
    server_state: Entity<ServerState>,
    database_tree: Entity<DatabaseTree>,
    query_editor: Entity<QueryEditor>,
    servers: Entity<Servers>,
    /// Open table tabs
    open_tables: Vec<OpenTable>,
    /// Index of the active tab (tables first, then query tab at the end)
    active_tab: usize,
    /// Pending table to open (needs window access, so deferred to render)
    pending_open: Option<(String, String)>,
    /// Pending table to open with filter (database, table, Vec<(column, value)>)
    pending_open_with_filter: Option<(String, String, Vec<(String, String)>)>,
    /// Whether to focus the active table_data on next render
    pending_focus: bool,
    /// Last table the observer opened (to avoid re-triggering on unrelated state changes)
    last_observed_table: Option<(String, String)>,
    tree_width: f32,
    _subscriptions: Vec<Subscription>,
}

impl Content {
    pub fn new(
        server_state: Entity<ServerState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let database_tree = cx.new(|cx| DatabaseTree::new(server_state.clone(), window, cx));
        let query_editor = cx.new(|cx| QueryEditor::new(server_state.clone(), window, cx));
        let servers = cx.new(|cx| Servers::new(server_state.clone(), window, cx));

        let tree_width = cx.global::<GlobalStore>().read(cx).database_tree_width();

        let mut subscriptions = vec![];

        subscriptions.push(cx.subscribe(&server_state, move |this, state_entity, event, cx| {
            match event {
                ServerEvent::ServerSelected(_) => {
                    this.open_tables.clear();
                    this.active_tab = 0;
                    this.last_observed_table = None;
                }
                ServerEvent::ConnectionFailed(server_id, error) => {
                    let server_name = state_entity
                        .read(cx)
                        .server(server_id)
                        .map(|server| server.name.clone())
                        .unwrap_or_else(|| server_id.to_string());
                    let notification = NotificationAction {
                        title: Some(format!("Connection failed: {}", server_name).into()),
                        category: NotificationCategory::Error,
                        message: error.clone().into(),
                    };

                    cx.update_global::<GlobalStore, ()>(|store, cx| {
                        let app_state = store.state();
                        app_state.update(cx, |_, cx| {
                            cx.emit(notification);
                        });
                    });
                }
                _ => {}
            }
            cx.notify();
        }));

        // Subscribe to state changes to open/focus table tabs when a table is selected
        subscriptions.push(cx.observe(&server_state, move |this, state, cx| {
            let state = state.read(cx);
            if let (Some(database), Some(table)) = (state.current_database(), state.current_table())
            {
                let current = (database.clone(), table.clone());
                // Only act if the selection actually changed
                if this.last_observed_table.as_ref() == Some(&current) {
                    return;
                }
                this.last_observed_table = Some(current);
                this.open_or_focus_table(database.clone(), table.clone(), cx);
            }
        }));

        Self {
            server_state,
            database_tree,
            query_editor,
            servers,
            open_tables: Vec::new(),
            active_tab: 0,
            pending_open: None,
            pending_open_with_filter: None,
            pending_focus: false,
            last_observed_table: None,
            tree_width,
            _subscriptions: subscriptions,
        }
    }

    /// Find an existing tab for this table, or open a new one.
    fn open_or_focus_table(&mut self, database: String, table: String, cx: &mut Context<Self>) {
        // Check if already open
        if let Some(idx) = self
            .open_tables
            .iter()
            .position(|t| t.database == database && t.table == table)
        {
            self.active_tab = idx;
            cx.notify();
            return;
        }

        // Create new table data and structure views
        // We need to defer the window-dependent init, so we use open_or_focus_table_with_window
        // Mark that we need to create a new tab; actual creation happens in render_editor
        // which has window access
        self.pending_open = Some((database, table));
        cx.notify();
    }

    fn create_table_tab(
        &mut self,
        database: String,
        table: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server_state = self.server_state.clone();
        let db = database.clone();
        let tbl = table.clone();

        let table_data = cx.new(|cx| {
            let mut td = TableData::new(server_state.clone(), window, cx);
            td.load_data(db.clone(), tbl.clone(), cx);
            td
        });

        let mut subs = vec![];

        // Subscribe to FK navigation events
        subs.push(cx.subscribe(
            &table_data,
            |this, _, event: &TableDataEvent, cx| match event {
                TableDataEvent::NavigateToForeignKey {
                    database,
                    table,
                    filters,
                } => {
                    this.open_table_with_filter(
                        database.clone(),
                        table.clone(),
                        filters.clone(),
                        cx,
                    );
                }
            },
        ));

        let db = database.clone();
        let tbl = table.clone();
        let table_structure = cx.new(|cx| {
            let mut ts = TableStructure::new(server_state.clone(), window, cx);
            ts.load_structure(db.clone(), tbl.clone(), cx);
            ts
        });

        self.open_tables.push(OpenTable {
            database,
            table,
            table_data: table_data.clone(),
            table_structure,
            sub_tab: SubTab::Data,
            _subscriptions: subs,
        });

        self.active_tab = self.open_tables.len() - 1;
        self.pending_focus = true;
    }

    fn open_table_with_filter(
        &mut self,
        database: String,
        table: String,
        filters: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        self.pending_open_with_filter = Some((database, table, filters));
        cx.notify();
    }

    fn create_table_tab_with_filter(
        &mut self,
        database: String,
        table: String,
        filters: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server_state = self.server_state.clone();
        let db = database.clone();
        let tbl = table.clone();
        let flt = filters.clone();

        let table_data = cx.new(|cx| {
            let mut td = TableData::new(server_state.clone(), window, cx);
            td.load_data_with_filter(db.clone(), tbl.clone(), flt, cx);
            td
        });

        let mut subs = vec![];

        subs.push(cx.subscribe(
            &table_data,
            |this, _, event: &TableDataEvent, cx| match event {
                TableDataEvent::NavigateToForeignKey {
                    database,
                    table,
                    filters,
                } => {
                    this.open_table_with_filter(
                        database.clone(),
                        table.clone(),
                        filters.clone(),
                        cx,
                    );
                }
            },
        ));

        let db = database.clone();
        let tbl = table.clone();
        let table_structure = cx.new(|cx| {
            let mut ts = TableStructure::new(server_state.clone(), window, cx);
            ts.load_structure(db.clone(), tbl.clone(), cx);
            ts
        });

        self.open_tables.push(OpenTable {
            database,
            table,
            table_data: table_data.clone(),
            table_structure,
            sub_tab: SubTab::Data,
            _subscriptions: subs,
        });

        self.active_tab = self.open_tables.len() - 1;
        self.pending_focus = true;
    }

    fn close_table(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.open_tables.len() {
            self.open_tables.remove(index);
            // Adjust active tab
            if self.open_tables.is_empty() {
                self.active_tab = 0; // Will show the query tab
            } else if self.active_tab >= self.open_tables.len() {
                self.active_tab = self.open_tables.len() - 1;
            }
            cx.notify();
        }
    }

    /// Query tab is at index == open_tables.len()
    fn is_query_tab_active(&self) -> bool {
        self.active_tab >= self.open_tables.len()
    }

    fn render_home(&self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.servers.clone())
    }

    fn render_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Handle deferred table tab creation (needs window access)
        if let Some((database, table)) = self.pending_open.take() {
            self.create_table_tab(database, table, window, cx);
        }
        if let Some((database, table, filters)) = self.pending_open_with_filter.take() {
            self.create_table_tab_with_filter(database, table, filters, window, cx);
        }

        // Focus the active table_data if pending
        if self.pending_focus {
            self.pending_focus = false;
            if let Some(open) = self.open_tables.get(self.active_tab) {
                open.table_data.read(cx).focus_handle(&*cx).focus(window);
            }
        }

        let active_tab = self.active_tab;

        // Build the tab bar
        let mut tab_bar = TabBar::new("editor-tabs")
            .px_2()
            .selected_index(active_tab)
            .on_click(cx.listener(|this, selected_index, _, cx| {
                this.active_tab = *selected_index;
                cx.notify();
            }));

        // Add table tabs with close buttons
        for (idx, open_table) in self.open_tables.iter().enumerate() {
            let label: SharedString =
                format!("{}.{}", open_table.database, open_table.table).into();
            tab_bar = tab_bar.child(
                Tab::new()
                    .label(label)
                    .suffix(
                        Button::new(("close-tab", idx))
                            .ghost()
                            .icon(IconName::Close)
                            .xsmall()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.close_table(idx, cx);
                            })),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, cx| {
                            this.close_table(idx, cx);
                        }),
                    ),
            );
        }

        // Add the query tab (always last, no close button)
        tab_bar = tab_bar.child(Tab::new().label("Query"));

        // Build the sub-tab bar and content for table tabs
        let content_area = if !self.is_query_tab_active() {
            let open = &self.open_tables[active_tab];
            let sub_tab = open.sub_tab;
            let table_data = open.table_data.clone();
            let table_structure = open.table_structure.clone();

            div()
                .flex_1()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(
                    TabBar::new("sub-tabs")
                        .underline()
                        .px_2()
                        .selected_index(match sub_tab {
                            SubTab::Data => 0,
                            SubTab::Structure => 1,
                        })
                        .on_click(cx.listener(move |this, selected_index, _, cx| {
                            if let Some(open) = this.open_tables.get_mut(this.active_tab) {
                                open.sub_tab = match selected_index {
                                    0 => SubTab::Data,
                                    _ => SubTab::Structure,
                                };
                            }
                            cx.notify();
                        }))
                        .child(Tab::new().label("Data"))
                        .child(Tab::new().label("Structure")),
                )
                .child(
                    div()
                        .flex_1()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .when(sub_tab == SubTab::Data, |this| this.child(table_data))
                        .when(sub_tab == SubTab::Structure, |this| {
                            this.child(table_structure)
                        }),
                )
        } else {
            div()
                .flex_1()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .child(self.query_editor.clone())
        };

        div().size_full().flex().child(
            h_resizable("database-tree-resizable")
                .child(
                    resizable_panel()
                        .size(px(self.tree_width))
                        .size_range(px(150.0)..px(400.0))
                        .child(self.database_tree.clone()),
                )
                .child(
                    resizable_panel().child(
                        div()
                            .size_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(tab_bar)
                            .child(content_area),
                    ),
                )
                .on_resize(cx.listener(|this, state: &Entity<ResizableState>, _, cx| {
                    if let Some(width) = state.read(cx).sizes().first() {
                        this.tree_width = width.to_f64() as f32;
                    }
                })),
        )
    }
}

impl Render for Content {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let route = cx.global::<GlobalStore>().read(cx).route();

        div()
            .size_full()
            .bg(cx.theme().background)
            .when(route == Route::Home, |this| {
                this.child(self.render_home(window, cx))
            })
            .when(route == Route::Editor, |this| {
                this.child(self.render_editor(window, cx))
            })
    }
}
