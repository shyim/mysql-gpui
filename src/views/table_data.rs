use crate::connection::{get_connection_manager, ForeignKeyInfo, QueryResult};
use crate::states::{
    i18n_table, load_filtered_table_data, load_table_data, ServerEvent, ServerState,
};
use gpui::{
    actions, div, prelude::*, px, Context, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, SharedString, Subscription,
    Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    clipboard::Clipboard,
    dialog::DialogButtonProps,
    h_flex,
    input::{InputEvent, InputState},
    label::Label,
    select::{Select, SelectEvent, SelectState},
    v_flex, ActiveTheme, Colorize, Disableable, Icon, IconName, IndexPath, Selectable, Sizable,
    StyledExt, WindowExt,
};
use std::collections::{HashMap, HashSet};
use tracing::info;

actions!(table_data, [ToggleFilter, DeleteSelectedRows]);

#[derive(Clone, Debug)]
pub enum TableDataEvent {
    /// Navigate to a foreign key relation
    NavigateToForeignKey {
        database: String,
        table: String,
        /// Pairs of (referenced_column, value) for the filter
        filters: Vec<(String, String)>,
    },
}

const DEFAULT_LIMIT: u32 = 100;
const DEFAULT_COLUMN_WIDTH: f32 = 150.0;
const MIN_COLUMN_WIDTH: f32 = 60.0;
const MAX_COLUMN_WIDTH: f32 = 600.0;

#[derive(Clone, Debug, PartialEq)]
pub enum FilterOperator {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    GreaterThan,
    LessThan,
    IsNull,
    IsNotNull,
}

impl FilterOperator {
    fn all_labels() -> Vec<&'static str> {
        vec![
            "=",
            "!=",
            "LIKE",
            "NOT LIKE",
            ">",
            "<",
            "IS NULL",
            "IS NOT NULL",
        ]
    }

    fn from_label(label: &str) -> Option<FilterOperator> {
        match label {
            "=" => Some(FilterOperator::Equals),
            "!=" => Some(FilterOperator::NotEquals),
            "LIKE" => Some(FilterOperator::Contains),
            "NOT LIKE" => Some(FilterOperator::NotContains),
            ">" => Some(FilterOperator::GreaterThan),
            "<" => Some(FilterOperator::LessThan),
            "IS NULL" => Some(FilterOperator::IsNull),
            "IS NOT NULL" => Some(FilterOperator::IsNotNull),
            _ => None,
        }
    }

    fn needs_value(&self) -> bool {
        !matches!(self, FilterOperator::IsNull | FilterOperator::IsNotNull)
    }

    fn to_sql(&self, column: &str, value: &str, is_binary: bool) -> String {
        let escaped_value = value.replace('\'', "''");

        // For binary columns, use hex format without quotes
        if is_binary && self.needs_value() {
            // Remove any existing 0x prefix and clean up the hex string
            let hex_value = escaped_value
                .trim_start_matches("0x")
                .trim_start_matches("0X")
                .to_lowercase();

            return match self {
                FilterOperator::Equals => format!("`{}` = 0x{}", column, hex_value),
                FilterOperator::NotEquals => format!("`{}` != 0x{}", column, hex_value),
                FilterOperator::Contains => {
                    format!("`{}` LIKE CONCAT('%', 0x{}, '%')", column, hex_value)
                }
                FilterOperator::NotContains => {
                    format!("`{}` NOT LIKE CONCAT('%', 0x{}, '%')", column, hex_value)
                }
                FilterOperator::GreaterThan => format!("`{}` > 0x{}", column, hex_value),
                FilterOperator::LessThan => format!("`{}` < 0x{}", column, hex_value),
                FilterOperator::IsNull => format!("`{}` IS NULL", column),
                FilterOperator::IsNotNull => format!("`{}` IS NOT NULL", column),
            };
        }

        match self {
            FilterOperator::Equals => format!("`{}` = '{}'", column, escaped_value),
            FilterOperator::NotEquals => format!("`{}` != '{}'", column, escaped_value),
            FilterOperator::Contains => format!("`{}` LIKE '%{}%'", column, escaped_value),
            FilterOperator::NotContains => format!("`{}` NOT LIKE '%{}%'", column, escaped_value),
            FilterOperator::GreaterThan => format!("`{}` > '{}'", column, escaped_value),
            FilterOperator::LessThan => format!("`{}` < '{}'", column, escaped_value),
            FilterOperator::IsNull => format!("`{}` IS NULL", column),
            FilterOperator::IsNotNull => format!("`{}` IS NOT NULL", column),
        }
    }
}

pub struct Filter {
    column: String,
    operator: FilterOperator,
    value_state: Entity<InputState>,
    column_select: Entity<SelectState<Vec<String>>>,
    operator_select: Entity<SelectState<Vec<&'static str>>>,
}

pub struct TableData {
    focus_handle: FocusHandle,
    server_state: Entity<ServerState>,
    current_database: Option<String>,
    current_table: Option<String>,
    data: Option<QueryResult>,
    error: Option<String>,
    is_loading: bool,
    limit: u32,
    offset: u32,
    /// Column widths indexed by column index
    column_widths: HashMap<usize, f32>,
    /// Currently resizing column index and start x position
    resizing_column: Option<(usize, f32, f32)>, // (column_index, start_x, initial_width)
    /// Active filters
    filters: Vec<Filter>,
    /// Show filter panel
    show_filters: bool,
    /// Available columns for filtering
    available_columns: Vec<String>,
    /// Column types for filtering (to detect binary columns)
    column_types: Vec<String>,
    /// Foreign keys for the current table
    foreign_keys: Vec<ForeignKeyInfo>,
    /// Pending prefilter to apply once data is loaded: Vec of (column, value) pairs
    prefilter: Option<Vec<(String, String)>>,
    /// Selected row indices
    selected_rows: HashSet<usize>,
    /// Last clicked row index (for shift-click range selection)
    last_clicked_row: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TableDataEvent> for TableData {}

impl Focusable for TableData {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TableData {
    pub fn new(
        server_state: Entity<ServerState>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.bind_keys([
            KeyBinding::new("cmd-f", ToggleFilter, None),
            KeyBinding::new("ctrl-f", ToggleFilter, None),
            KeyBinding::new("backspace", DeleteSelectedRows, None),
            KeyBinding::new("delete", DeleteSelectedRows, None),
        ]);

        let focus_handle = cx.focus_handle();
        let mut subscriptions = vec![];

        subscriptions.push(cx.subscribe(&server_state, |this, _state, event, cx| {
            match event {
                ServerEvent::TableDataLoaded(database, table, result) => {
                    info!(
                        database = %database,
                        table = %table,
                        current_db = ?this.current_database,
                        current_table = ?this.current_table,
                        rows = %result.rows.len(),
                        "TableData received TableDataLoaded event"
                    );
                    if this.current_database.as_ref() == Some(database)
                        && this.current_table.as_ref() == Some(table)
                    {
                        info!("TableData: updating data, setting is_loading=false");
                        // Update available columns and types for filters
                        this.available_columns = result.columns.clone();
                        this.column_types = result.column_types.clone();
                        this.data = Some(result.clone());
                        this.error = None;
                        this.is_loading = false;

                        // Prefilter will be applied in render() where we have window access
                    }
                }
                ServerEvent::ForeignKeysLoaded(database, table, fks) => {
                    if this.current_database.as_ref() == Some(database)
                        && this.current_table.as_ref() == Some(table)
                    {
                        this.foreign_keys = fks.clone();
                    }
                }
                ServerEvent::QueryFailed(error) => {
                    info!(error = %error, "TableData received QueryFailed event");
                    this.error = Some(error.clone());
                    this.data = None;
                    this.is_loading = false;
                }
                _ => return,
            }
            cx.notify();
        }));

        Self {
            focus_handle,
            server_state,
            current_database: None,
            current_table: None,
            data: None,
            error: None,
            is_loading: false,
            limit: DEFAULT_LIMIT,
            offset: 0,
            column_widths: HashMap::new(),
            resizing_column: None,
            filters: Vec::new(),
            show_filters: false,
            available_columns: Vec::new(),
            column_types: Vec::new(),
            foreign_keys: Vec::new(),
            prefilter: None,
            selected_rows: HashSet::new(),
            last_clicked_row: None,
            _subscriptions: subscriptions,
        }
    }

    fn get_column_width(&self, col_idx: usize) -> Pixels {
        px(*self
            .column_widths
            .get(&col_idx)
            .unwrap_or(&DEFAULT_COLUMN_WIDTH))
    }

    fn get_total_table_width(&self, num_columns: usize) -> Pixels {
        let total: f32 = (0..num_columns)
            .map(|col_idx| {
                *self
                    .column_widths
                    .get(&col_idx)
                    .unwrap_or(&DEFAULT_COLUMN_WIDTH)
            })
            .sum();
        px(total)
    }

    fn start_resize(&mut self, col_idx: usize, x: f32, cx: &mut Context<Self>) {
        let current_width = *self
            .column_widths
            .get(&col_idx)
            .unwrap_or(&DEFAULT_COLUMN_WIDTH);
        self.resizing_column = Some((col_idx, x, current_width));
        cx.notify();
    }

    fn update_resize(&mut self, x: f32, cx: &mut Context<Self>) {
        if let Some((col_idx, start_x, initial_width)) = self.resizing_column {
            let delta = x - start_x;
            let new_width = (initial_width + delta).clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH);
            self.column_widths.insert(col_idx, new_width);
            cx.notify();
        }
    }

    fn stop_resize(&mut self, cx: &mut Context<Self>) {
        self.resizing_column = None;
        cx.notify();
    }

    pub fn load_data(&mut self, database: String, table: String, cx: &mut Context<Self>) {
        self.current_database = Some(database.clone());
        self.current_table = Some(table.clone());
        self.is_loading = true;
        self.error = None;
        self.data = None;
        self.offset = 0;
        self.column_widths.clear();
        self.resizing_column = None;
        self.filters.clear();
        self.show_filters = false;
        self.available_columns.clear();
        self.column_types.clear();
        self.foreign_keys.clear();
        cx.notify();

        let limit = self.limit;
        let offset = self.offset;
        self.server_state.update(cx, |state, cx| {
            load_table_data(state, database, table, limit, offset, cx);
        });
    }

    /// Load data with a pre-applied filter (used for FK navigation)
    /// filters: Vec of (column_name, value) pairs
    pub fn load_data_with_filter(
        &mut self,
        database: String,
        table: String,
        filters: Vec<(String, String)>,
        cx: &mut Context<Self>,
    ) {
        self.current_database = Some(database.clone());
        self.current_table = Some(table.clone());
        self.is_loading = true;
        self.error = None;
        self.data = None;
        self.offset = 0;
        self.column_widths.clear();
        self.resizing_column = None;
        self.filters.clear();
        self.show_filters = true;
        self.available_columns.clear();
        self.column_types.clear();
        self.foreign_keys.clear();
        self.prefilter = Some(filters);
        cx.notify();

        let limit = self.limit;
        let offset = self.offset;
        self.server_state.update(cx, |state, cx| {
            load_table_data(state, database, table, limit, offset, cx);
        });
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if let (Some(database), Some(table)) = (&self.current_database, &self.current_table) {
            let database = database.clone();
            let table = table.clone();
            self.is_loading = true;
            cx.notify();

            let limit = self.limit;
            let offset = self.offset;

            // Build WHERE clause from filters
            let where_clause = self.build_where_clause(cx);

            self.server_state.update(cx, |state, cx| {
                if where_clause.is_empty() {
                    load_table_data(state, database, table, limit, offset, cx);
                } else {
                    load_filtered_table_data(
                        state,
                        database,
                        table,
                        where_clause,
                        limit,
                        offset,
                        cx,
                    );
                }
            });
        }
    }

    fn build_where_clause(&self, cx: &Context<Self>) -> String {
        let conditions: Vec<String> = self
            .filters
            .iter()
            .filter_map(|f| {
                let value = f.value_state.read(cx).text().to_string();
                if f.operator.needs_value() && value.is_empty() {
                    return None;
                }
                // Check if this column is a binary type
                let is_binary = self.is_binary_column(&f.column);
                Some(f.operator.to_sql(&f.column, &value, is_binary))
            })
            .collect();

        conditions.join(" AND ")
    }

    /// Find the foreign key that contains the given column name
    fn get_fk_for_column(&self, column_name: &str) -> Option<&ForeignKeyInfo> {
        self.foreign_keys
            .iter()
            .find(|fk| fk.columns.contains(&column_name.to_string()))
    }

    fn is_binary_column(&self, column_name: &str) -> bool {
        if let Some(idx) = self.available_columns.iter().position(|c| c == column_name) {
            if let Some(col_type) = self.column_types.get(idx) {
                let col_type_lower = col_type.to_lowercase();
                return col_type_lower == "binary"
                    || col_type_lower == "varbinary"
                    || col_type_lower == "blob"
                    || col_type_lower == "tinyblob"
                    || col_type_lower == "mediumblob"
                    || col_type_lower == "longblob";
            }
        }
        false
    }

    fn add_filter_with_values(
        &mut self,
        column: String,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let columns = self.available_columns.clone();
        let filter_idx = self.filters.len();

        let value_state = cx.new(|cx| InputState::new(window, cx).placeholder("Value..."));
        value_state.update(cx, |state, cx| {
            state.set_value(value, window, cx);
        });

        cx.subscribe(&value_state, move |this, _, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.apply_filters(cx);
            }
        })
        .detach();

        // Find the index of the column in available_columns
        let col_idx = columns.iter().position(|c| c == &column).unwrap_or(0);
        let column_select =
            cx.new(|cx| SelectState::new(columns, Some(IndexPath::new(col_idx)), window, cx));

        cx.subscribe(
            &column_select,
            move |this, _, event: &SelectEvent<Vec<String>>, cx| {
                if let SelectEvent::Confirm(Some(selected_column)) = event {
                    this.update_filter_column(filter_idx, selected_column.clone(), cx);
                }
            },
        )
        .detach();

        let operators = FilterOperator::all_labels().into_iter().collect::<Vec<_>>();
        let operator_select =
            cx.new(|cx| SelectState::new(operators, Some(IndexPath::new(0)), window, cx));

        cx.subscribe(
            &operator_select,
            move |this, _, event: &SelectEvent<Vec<&'static str>>, cx| {
                if let SelectEvent::Confirm(Some(selected_op)) = event {
                    if let Some(op) = FilterOperator::from_label(selected_op) {
                        let auto_apply = !op.needs_value();
                        this.update_filter_operator(filter_idx, op, cx);
                        if auto_apply {
                            this.apply_filters(cx);
                        }
                    }
                }
            },
        )
        .detach();

        self.filters.push(Filter {
            column,
            operator: FilterOperator::Equals,
            value_state,
            column_select,
            operator_select,
        });
        cx.notify();
    }

    fn add_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(first_column) = self.available_columns.first().cloned() {
            let columns = self.available_columns.clone();
            let filter_idx = self.filters.len();

            let value_state = cx.new(|cx| InputState::new(window, cx).placeholder("Value..."));

            // Subscribe to value input Enter key
            cx.subscribe(&value_state, move |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.apply_filters(cx);
                }
            })
            .detach();

            // Create column select state
            let column_select =
                cx.new(|cx| SelectState::new(columns, Some(IndexPath::new(0)), window, cx));

            // Subscribe to column select events
            cx.subscribe(
                &column_select,
                move |this, _, event: &SelectEvent<Vec<String>>, cx| {
                    if let SelectEvent::Confirm(Some(selected_column)) = event {
                        this.update_filter_column(filter_idx, selected_column.clone(), cx);
                    }
                },
            )
            .detach();

            // Create operator select state
            let operators = FilterOperator::all_labels()
                .into_iter()
                .map(|s| s)
                .collect::<Vec<_>>();
            let operator_select =
                cx.new(|cx| SelectState::new(operators, Some(IndexPath::new(0)), window, cx));

            // Subscribe to operator select events
            cx.subscribe(
                &operator_select,
                move |this, _, event: &SelectEvent<Vec<&'static str>>, cx| {
                    if let SelectEvent::Confirm(Some(selected_op)) = event {
                        if let Some(op) = FilterOperator::from_label(selected_op) {
                            let auto_apply = !op.needs_value();
                            this.update_filter_operator(filter_idx, op, cx);
                            // Auto-apply for IS NULL / IS NOT NULL
                            if auto_apply {
                                this.apply_filters(cx);
                            }
                        }
                    }
                },
            )
            .detach();

            self.filters.push(Filter {
                column: first_column,
                operator: FilterOperator::Equals,
                value_state,
                column_select,
                operator_select,
            });
            cx.notify();
        }
    }

    fn remove_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.filters.len() {
            self.filters.remove(index);
            cx.notify();
        }
    }

    fn update_filter_column(&mut self, index: usize, column: String, cx: &mut Context<Self>) {
        if let Some(filter) = self.filters.get_mut(index) {
            filter.column = column;
            cx.notify();
        }
    }

    fn update_filter_operator(
        &mut self,
        index: usize,
        operator: FilterOperator,
        cx: &mut Context<Self>,
    ) {
        if let Some(filter) = self.filters.get_mut(index) {
            filter.operator = operator;
            cx.notify();
        }
    }

    fn toggle_filters(&mut self, cx: &mut Context<Self>) {
        self.show_filters = !self.show_filters;
        // When closing the filter panel, clear all filters and reload
        if !self.show_filters && (!self.filters.is_empty() || self.prefilter.is_some()) {
            self.filters.clear();
            self.prefilter = None;
            self.offset = 0;
            self.reload(cx);
        }
        cx.notify();
    }

    fn apply_filters(&mut self, cx: &mut Context<Self>) {
        self.offset = 0;
        self.selected_rows.clear();
        self.last_clicked_row = None;
        self.reload(cx);
    }

    fn clear_filters(&mut self, cx: &mut Context<Self>) {
        self.filters.clear();
        self.prefilter = None;
        self.offset = 0;
        self.reload(cx);
    }

    fn handle_row_click(&mut self, row_idx: usize, shift: bool, cmd: bool, cx: &mut Context<Self>) {
        if shift {
            // Shift-click: select range from last clicked to current
            if let Some(last) = self.last_clicked_row {
                let start = last.min(row_idx);
                let end = last.max(row_idx);
                for i in start..=end {
                    self.selected_rows.insert(i);
                }
            } else {
                self.selected_rows.insert(row_idx);
            }
        } else if cmd {
            // Cmd/Ctrl-click: toggle individual row
            if self.selected_rows.contains(&row_idx) {
                self.selected_rows.remove(&row_idx);
            } else {
                self.selected_rows.insert(row_idx);
            }
        } else {
            // Regular click: select only this row
            self.selected_rows.clear();
            self.selected_rows.insert(row_idx);
        }
        self.last_clicked_row = Some(row_idx);
        cx.notify();
    }

    fn confirm_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_rows.is_empty() {
            return;
        }

        let data = match &self.data {
            Some(d) => d,
            None => return,
        };

        if data.primary_key_columns.is_empty() {
            return;
        }

        let count = self.selected_rows.len();

        // Collect PK values for selected rows
        let pk_columns = data.primary_key_columns.clone();
        let columns = data.columns.clone();
        let column_types_map: HashMap<String, String> = data
            .columns
            .iter()
            .zip(data.column_types.iter())
            .map(|(c, t)| (c.clone(), t.clone()))
            .collect();

        let pk_values: Vec<Vec<(String, String)>> = self
            .selected_rows
            .iter()
            .filter_map(|&row_idx| {
                let row = data.rows.get(row_idx)?;
                let pairs: Vec<(String, String)> = pk_columns
                    .iter()
                    .filter_map(|pk_col| {
                        let col_idx = columns.iter().position(|c| c == pk_col)?;
                        let val = row.get(col_idx)?;
                        Some((pk_col.clone(), val.clone()))
                    })
                    .collect();
                if pairs.len() == pk_columns.len() {
                    Some(pairs)
                } else {
                    None
                }
            })
            .collect();

        let server_id = self.server_state.read(cx).server_id().to_string();
        let database = self.current_database.clone().unwrap_or_default();
        let table = self.current_table.clone().unwrap_or_default();

        let entity = cx.entity().downgrade();

        window.open_dialog(cx, move |dialog, _window, _cx| {
            let pk_values = pk_values.clone();
            let server_id = server_id.clone();
            let database = database.clone();
            let table = table.clone();
            let column_types_map = column_types_map.clone();
            let entity = entity.clone();

            dialog
                .title(format!("Delete {} row{}?", count, if count > 1 { "s" } else { "" }))
                .child(
                    Label::new("This action cannot be undone. The selected rows will be permanently deleted from the database.")
                )
                .confirm()
                .button_props(
                    DialogButtonProps::default()
                        .ok_text("Delete")
                        .ok_variant(gpui_component::button::ButtonVariant::Danger)
                )
                .on_ok(move |_, window, cx| {
                    let pk_values = pk_values.clone();
                    let server_id = server_id.clone();
                    let database = database.clone();
                    let table = table.clone();
                    let column_types_map = column_types_map.clone();
                    let entity = entity.clone();

                    // Execute deletion in background
                    window.spawn(cx, async move |async_cx| {
                        let result = std::thread::spawn(move || {
                            let manager = get_connection_manager();
                            if let Some(pool) = manager.get_pool(&server_id) {
                                manager.delete_rows(&pool, &database, &table, &pk_values, &column_types_map)
                            } else {
                                Err(crate::error::Error::Connection("No pool".into()))
                            }
                        })
                        .join()
                        .unwrap_or(Err(crate::error::Error::Connection("Thread panicked".into())));

                        let _ = entity.update(async_cx, |this, cx| {
                            match result {
                                Ok(_) => {
                                    this.selected_rows.clear();
                                    this.last_clicked_row = None;
                                    this.reload(cx);
                                }
                                Err(e) => {
                                    this.error = Some(e.to_string());
                                    cx.notify();
                                }
                            }
                        });
                    }).detach();
                    true
                })
        });
    }

    fn next_page(&mut self, cx: &mut Context<Self>) {
        self.offset += self.limit;
        self.reload(cx);
    }

    fn prev_page(&mut self, cx: &mut Context<Self>) {
        self.offset = self.offset.saturating_sub(self.limit);
        self.reload(cx);
    }

    fn render_toolbar(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let table_name = self.current_table.as_deref().unwrap_or("-");
        let filter_count = self.filters.len();
        let has_filters = filter_count > 0;

        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .child(Icon::new(IconName::File).size(px(16.0)))
                    .child(Label::new(table_name.to_string()).font_semibold())
                    .when(has_filters, |this| {
                        this.child(
                            Label::new(format!(
                                "({} filter{})",
                                filter_count,
                                if filter_count == 1 { "" } else { "s" }
                            ))
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("filter-toggle")
                            .ghost()
                            .icon(IconName::Search)
                            .tooltip("Toggle Filters")
                            .when(self.show_filters, |this| this.selected(true))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_filters(cx);
                            })),
                    )
                    .child(
                        Button::new("prev-page")
                            .ghost()
                            .icon(IconName::ChevronLeft)
                            .disabled(self.offset == 0 || self.is_loading)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.prev_page(cx);
                            })),
                    )
                    .child(
                        Label::new(format!(
                            "{}-{}",
                            self.offset + 1,
                            self.offset
                                + self.data.as_ref().map(|d| d.rows.len() as u32).unwrap_or(0)
                        ))
                        .text_sm(),
                    )
                    .child(
                        Button::new("next-page")
                            .ghost()
                            .icon(IconName::ChevronRight)
                            .disabled(
                                self.is_loading
                                    || self
                                        .data
                                        .as_ref()
                                        .map(|d| d.rows.len() < self.limit as usize)
                                        .unwrap_or(true),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.next_page(cx);
                            })),
                    )
                    .child(
                        Button::new("refresh")
                            .ghost()
                            .icon(IconName::Redo)
                            .tooltip(i18n_table(cx, "refresh"))
                            .disabled(self.is_loading)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reload(cx);
                            })),
                    ),
            )
    }

    fn render_filter_panel(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .w_full()
            .p_2()
            .gap_2()
            .bg(cx.theme().background)
            .border_b_1()
            .border_color(cx.theme().border)
            // Filter rows
            .children(self.filters.iter().enumerate().map(|(idx, filter)| {
                let value_state = filter.value_state.clone();
                let needs_value = filter.operator.needs_value();
                let column_select = filter.column_select.clone();
                let operator_select = filter.operator_select.clone();

                h_flex()
                    .gap_2()
                    .items_center()
                    // Column selector dropdown
                    .child(
                        div()
                            .w(px(150.0))
                            .child(Select::new(&column_select).small().placeholder("Column...")),
                    )
                    // Operator selector dropdown
                    .child(
                        div().w(px(120.0)).child(
                            Select::new(&operator_select)
                                .small()
                                .placeholder("Operator..."),
                        ),
                    )
                    // Value input
                    .child(
                        div()
                            .flex_1()
                            .when(needs_value, |this| {
                                this.child(
                                    gpui_component::input::Input::new(&value_state)
                                        .small()
                                        .w_full(),
                                )
                            })
                            .when(!needs_value, |this| {
                                this.child(
                                    Label::new("(no value needed)")
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground),
                                )
                            }),
                    )
                    // Remove button
                    .child(
                        Button::new(("remove-filter", idx))
                            .ghost()
                            .icon(IconName::Close)
                            .xsmall()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_filter(idx, cx);
                            })),
                    )
            }))
            // Action buttons
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("add-filter")
                            .ghost()
                            .icon(IconName::Plus)
                            .label("Add Filter")
                            .small()
                            .disabled(self.available_columns.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.add_filter(window, cx);
                            })),
                    )
                    .child(
                        Button::new("apply-filters")
                            .primary()
                            .label("Apply")
                            .small()
                            .disabled(self.is_loading)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.apply_filters(cx);
                            })),
                    )
                    .when(!self.filters.is_empty(), |this| {
                        this.child(
                            Button::new("clear-filters")
                                .ghost()
                                .label("Clear All")
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.clear_filters(cx);
                                })),
                        )
                    }),
            )
    }

    fn render_table(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header_bg = if cx.theme().is_dark() {
            cx.theme().background.lighten(0.5)
        } else {
            cx.theme().background.darken(0.03)
        };

        if self.is_loading {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new(i18n_table(cx, "loading")))
                .into_any_element();
        }

        if let Some(error) = &self.error {
            return v_flex()
                .p_4()
                .gap_2()
                .child(
                    h_flex()
                        .gap_2()
                        .child(Icon::new(IconName::CircleX).text_color(cx.theme().danger))
                        .child(
                            Label::new(i18n_table(cx, "error"))
                                .font_semibold()
                                .text_color(cx.theme().danger),
                        ),
                )
                .child(
                    Label::new(error.clone())
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
                .into_any_element();
        }

        if let Some(data) = &self.data {
            if data.columns.is_empty() {
                return v_flex()
                    .items_center()
                    .justify_center()
                    .size_full()
                    .child(
                        Label::new(i18n_table(cx, "no_data"))
                            .text_color(cx.theme().muted_foreground),
                    )
                    .into_any_element();
            }

            let border_color = cx.theme().border;
            let is_resizing = self.resizing_column.is_some();
            let total_width = self.get_total_table_width(data.columns.len());

            // Use relative/absolute positioning to properly contain the scrollable area
            return div()
                .size_full()
                .relative()
                .child(
                    div()
                        .id("table-data-scroll")
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .overflow_scroll()
                        .when(is_resizing, |this| {
                            this.on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                                this.update_resize(event.position.x.into(), cx);
                            }))
                            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.stop_resize(cx);
                            }))
                        })
                        .child(
                            div()
                                .w(total_width)
                        // Header row
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_row()
                                .bg(header_bg)
                                .border_b_1()
                                .border_color(border_color)
                                .children(data.columns.iter().enumerate().map(|(col_idx, col)| {
                                    let col_width = self.get_column_width(col_idx);
                                    div()
                                        .relative()
                                        .w(col_width)
                                        .flex_shrink_0()
                                        .px_2()
                                        .py_1()
                                        .border_r_1()
                                        .border_color(border_color)
                                        .child(Label::new(col.clone()).text_sm().font_semibold().text_ellipsis())
                                        // Resize handle
                                        .child(
                                            div()
                                                .id(("resize-handle", col_idx))
                                                .absolute()
                                                .right_0()
                                                .top_0()
                                                .bottom_0()
                                                .w(px(6.0))
                                                .cursor_col_resize()
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                                    let x: f32 = event.position.x.into();
                                                    this.start_resize(col_idx, x, cx);
                                                }))
                                        )
                                })),
                        )
                        // Data rows
                        .children(data.rows.iter().enumerate().map(|(row_idx, row)| {
                            let is_selected = self.selected_rows.contains(&row_idx);
                            let row_bg = if is_selected {
                                cx.theme().selection
                            } else if row_idx % 2 == 0 {
                                cx.theme().background
                            } else {
                                header_bg
                            };
                            div()
                                .id(("row", row_idx))
                                .w_full()
                                .flex()
                                .flex_row()
                                .bg(row_bg)
                                .when(!is_selected, |this| {
                                    this.hover(|this| this.bg(cx.theme().list_hover))
                                })
                                .border_b_1()
                                .border_color(border_color)
                                .when(is_selected, |this| {
                                    this.border_l_2()
                                        .border_color(cx.theme().primary)
                                })
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                    this.handle_row_click(
                                        row_idx,
                                        event.modifiers.shift,
                                        event.modifiers.platform,
                                        cx,
                                    );
                                }))
                                .children(row.iter().enumerate().map(|(col_idx, cell)| {
                                    let cell_id: SharedString =
                                        format!("cell-{}-{}", row_idx, col_idx).into();
                                    let copy_id: SharedString =
                                        format!("copy-{}-{}", row_idx, col_idx).into();
                                    let cell_value = cell.clone();
                                    let col_width = self.get_column_width(col_idx);

                                    // Check if this column is part of a foreign key
                                    let col_name = data.columns.get(col_idx).cloned().unwrap_or_default();
                                    let fk = self.get_fk_for_column(&col_name);
                                    let has_fk = fk.is_some() && cell != "NULL";

                                    // Build FK navigation data: collect values for all columns in the FK
                                    let fk_nav = fk.and_then(|fk_info| {
                                        if cell == "NULL" {
                                            return None;
                                        }
                                        let filters: Vec<(String, String)> = fk_info
                                            .columns
                                            .iter()
                                            .zip(fk_info.referenced_columns.iter())
                                            .filter_map(|(local_col, ref_col)| {
                                                let local_idx = data.columns.iter().position(|c| c == local_col)?;
                                                let val = row.get(local_idx)?;
                                                if val == "NULL" {
                                                    return None;
                                                }
                                                Some((ref_col.clone(), val.clone()))
                                            })
                                            .collect();
                                        if filters.is_empty() {
                                            return None;
                                        }
                                        Some((fk_info.referenced_database.clone(), fk_info.referenced_table.clone(), filters))
                                    });

                                    div()
                                        .id(cell_id.clone())
                                        .group(cell_id.clone())
                                        .relative()
                                        .w(col_width)
                                        .flex_shrink_0()
                                        .px_2()
                                        .py_1()
                                        .border_r_1()
                                        .border_color(border_color)
                                        .overflow_hidden()
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .child(
                                                    Label::new(cell.clone())
                                                        .text_sm()
                                                        .text_ellipsis()
                                                        .when(cell == "NULL", |this| {
                                                            this.text_color(cx.theme().muted_foreground)
                                                        }),
                                                )
                                                .when(has_fk, |this| {
                                                    this.child(
                                                        Icon::new(IconName::ArrowRight)
                                                            .size(px(12.0))
                                                            .text_color(cx.theme().muted_foreground),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .absolute()
                                                .right_0()
                                                .top_0()
                                                .bottom_0()
                                                .px_1()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .invisible()
                                                .group_hover(&cell_id, |this| this.visible().bg(row_bg))
                                                .when_some(fk_nav, |this, (ref_db, ref_table, filters)| {
                                                    this.child(
                                                        Button::new(("fk-nav", row_idx * 1000 + col_idx))
                                                            .ghost()
                                                            .icon(IconName::ExternalLink)
                                                            .xsmall()
                                                            .on_click(cx.listener(move |_this, _, _, cx| {
                                                                cx.emit(TableDataEvent::NavigateToForeignKey {
                                                                    database: ref_db.clone(),
                                                                    table: ref_table.clone(),
                                                                    filters: filters.clone(),
                                                                });
                                                            })),
                                                    )
                                                })
                                                .child(Clipboard::new(copy_id).value(cell_value)),
                                        )
                                }))
                        })),
                    ),
                )
                .into_any_element();
        }

        v_flex()
            .items_center()
            .justify_center()
            .size_full()
            .gap_2()
            .child(
                Icon::new(IconName::File)
                    .size(px(32.0))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                Label::new(i18n_table(cx, "select_table"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .into_any_element()
    }
}

impl Render for TableData {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Apply pending prefilter now that we have window access
        if self.prefilter.is_some() && !self.available_columns.is_empty() {
            let filters = self.prefilter.take().unwrap();
            for (column, value) in &filters {
                self.add_filter_with_values(column.clone(), value.clone(), window, cx);
            }
            self.apply_filters(cx);
        }

        v_flex()
            .id("table-data-container")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &ToggleFilter, _, cx| {
                this.toggle_filters(cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteSelectedRows, window, cx| {
                this.confirm_delete(window, cx);
            }))
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .child(self.render_toolbar(window, cx))
            .when(self.show_filters, |this| {
                this.child(self.render_filter_panel(window, cx))
            })
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.render_table(window, cx)),
            )
    }
}
