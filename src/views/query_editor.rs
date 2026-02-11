use crate::connection::QueryResult;
use crate::states::{ServerEvent, ServerState, i18n_query, run_query};
use anyhow::Result;
use gpui::{Context, Entity, Subscription, Task, Window, div, prelude::*, px};
use gpui_component::{
    ActiveTheme, Colorize, Disableable, Icon, IconName, StyledExt,
    button::{Button, ButtonVariants},
    h_flex,
    highlighter::Language,
    input::{CompletionProvider, Input, InputEvent, InputState, Rope, RopeExt, TabSize},
    label::Label,
    v_flex,
};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    TextEdit,
};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use tree_sitter::{Node, Parser, Tree};

const QUERY_EDITOR_MIN_HEIGHT: f32 = 160.0;
const QUERY_EDITOR_TAB_SIZE: usize = 2;
const QUERY_LANGUAGE: &str = "sql";
const SQL_KEYWORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "INNER JOIN",
    "OUTER JOIN",
    "ON",
    "GROUP BY",
    "ORDER BY",
    "HAVING",
    "LIMIT",
    "OFFSET",
    "INSERT INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE FROM",
    "CREATE TABLE",
    "ALTER TABLE",
    "DROP TABLE",
    "TRUNCATE TABLE",
    "DESCRIBE",
    "SHOW TABLES",
];
const TABLE_CONTEXT_KEYWORDS: &[&str] = &["FROM", "JOIN", "INTO", "UPDATE", "TABLE", "DESCRIBE"];
const COLUMN_CONTEXT_KEYWORDS: &[&str] = &[
    "SELECT", "WHERE", "ON", "SET", "HAVING", "ORDER", "GROUP", "BY", "AND", "OR",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompletionContextKind {
    Tables,
    Columns,
    Mixed,
}

#[derive(Debug)]
struct SqlToken {
    kind: String,
    text: String,
    start: usize,
    end: usize,
}

struct CompletionAnalysis {
    context_kind: CompletionContextKind,
    referenced_tables: Vec<String>,
    alias_to_table: HashMap<String, String>,
    qualifier: Option<String>,
}

impl Default for CompletionAnalysis {
    fn default() -> Self {
        Self {
            context_kind: CompletionContextKind::Mixed,
            referenced_tables: Vec::new(),
            alias_to_table: HashMap::new(),
            qualifier: None,
        }
    }
}

#[derive(Clone)]
struct SqlCompletionProvider {
    server_state: Entity<ServerState>,
    parser: Rc<RefCell<Option<Parser>>>,
    column_cache: Rc<RefCell<HashMap<String, Vec<String>>>>,
}

impl SqlCompletionProvider {
    fn new(server_state: Entity<ServerState>) -> Self {
        let mut parser = Parser::new();
        let language = tree_sitter_sequel::LANGUAGE.into();
        let parser = parser.set_language(&language).ok().map(|_| parser);

        Self {
            server_state,
            parser: Rc::new(RefCell::new(parser)),
            column_cache: Rc::new(RefCell::new(HashMap::new())),
        }
    }

    fn is_ident_char(ch: char) -> bool {
        ch.is_ascii_alphanumeric() || ch == '_'
    }

    fn previous_char_boundary(text: &str, boundary: usize) -> Option<(usize, char)> {
        text[..boundary]
            .char_indices()
            .next_back()
            .map(|(ix, ch)| (ix, ch))
    }

    fn find_word_start(text: &str, mut byte_offset: usize) -> usize {
        while byte_offset > 0 {
            let Some((prev_ix, ch)) = Self::previous_char_boundary(text, byte_offset) else {
                break;
            };
            if !Self::is_ident_char(ch) {
                break;
            }
            byte_offset = prev_ix;
        }
        byte_offset
    }

    fn current_prefix(text: &str, offset: usize) -> (usize, usize, String) {
        let start = Self::find_word_start(text, offset);
        let prefix = text[start..offset].to_string();
        (start, offset, prefix)
    }

    fn collect_leaf_tokens(node: Node<'_>, source: &[u8], tokens: &mut Vec<SqlToken>) {
        if node.child_count() == 0 {
            let start = node.start_byte();
            let end = node.end_byte();
            if start < end {
                let text = node.utf8_text(source).ok().unwrap_or("").to_string();
                if !text.trim().is_empty() {
                    tokens.push(SqlToken {
                        kind: node.kind().to_string(),
                        text,
                        start,
                        end,
                    });
                }
            }
            return;
        }

        let mut cursor = node.walk();
        if cursor.goto_first_child() {
            loop {
                Self::collect_leaf_tokens(cursor.node(), source, tokens);
                if !cursor.goto_next_sibling() {
                    break;
                }
            }
        }
    }

    fn parse_tree_and_tokens(&self, text: &str) -> Option<(Tree, Vec<SqlToken>)> {
        let mut parser_guard = self.parser.borrow_mut();
        let parser = parser_guard.as_mut()?;
        let tree = parser.parse(text, None)?;

        let mut tokens = Vec::new();
        Self::collect_leaf_tokens(tree.root_node(), text.as_bytes(), &mut tokens);
        tokens.sort_by_key(|token| token.start);

        Some((tree, tokens))
    }

    fn previous_token(tokens: &[SqlToken], byte_offset: usize) -> Option<&SqlToken> {
        tokens
            .iter()
            .rev()
            .find(|token| token.end <= byte_offset && token.kind != "comment")
    }

    fn previous_keyword(tokens: &[SqlToken], byte_offset: usize) -> Option<String> {
        tokens
            .iter()
            .rev()
            .filter(|token| token.end <= byte_offset && token.kind != "comment")
            .find_map(|token| {
                token
                    .kind
                    .strip_prefix("keyword_")
                    .map(|value| value.replace('_', " ").to_ascii_uppercase())
            })
    }

    fn is_identifier_token(token: &SqlToken) -> bool {
        token.kind == "identifier"
    }

    fn normalize_identifier(raw: &str) -> String {
        raw.trim()
            .trim_matches('`')
            .trim_matches('"')
            .trim_matches('\'')
            .to_string()
    }

    fn table_references_before_offset(
        tokens: &[SqlToken],
        byte_offset: usize,
    ) -> Vec<(String, Option<String>)> {
        let mut result = Vec::new();
        let mut expect_table = false;
        let mut in_table_list = false;
        let mut ix = 0;

        while ix < tokens.len() {
            let token = &tokens[ix];
            if token.start >= byte_offset {
                break;
            }

            if let Some(keyword) = token.kind.strip_prefix("keyword_") {
                let keyword = keyword.to_ascii_uppercase();
                match keyword.as_str() {
                    "FROM" | "JOIN" | "INTO" | "UPDATE" => {
                        expect_table = true;
                        in_table_list = true;
                        ix += 1;
                        continue;
                    }
                    "WHERE" | "GROUP" | "ORDER" | "HAVING" | "LIMIT" | "OFFSET" | "SET"
                    | "VALUES" => {
                        expect_table = false;
                        in_table_list = false;
                    }
                    _ => {}
                }
            }

            if in_table_list && token.text == "," {
                expect_table = true;
                ix += 1;
                continue;
            }

            if !expect_table {
                ix += 1;
                continue;
            }

            if token.text == "(" {
                // FROM (subquery) ...
                expect_table = false;
                ix += 1;
                continue;
            }

            if !Self::is_identifier_token(token) {
                ix += 1;
                continue;
            }

            // Handle optional schema.table by preferring the segment after dot.
            let mut table_name = Self::normalize_identifier(&token.text);
            ix += 1;
            if ix + 1 < tokens.len()
                && tokens[ix].text == "."
                && tokens[ix + 1].start < byte_offset
                && Self::is_identifier_token(&tokens[ix + 1])
            {
                table_name = Self::normalize_identifier(&tokens[ix + 1].text);
                ix += 2;
            }

            if table_name.is_empty() {
                expect_table = false;
                continue;
            }

            let mut alias = None;
            if ix < tokens.len()
                && tokens[ix].start < byte_offset
                && tokens[ix].kind == "keyword_as"
            {
                ix += 1;
            }
            if ix < tokens.len()
                && tokens[ix].start < byte_offset
                && Self::is_identifier_token(&tokens[ix])
            {
                let alias_name = Self::normalize_identifier(&tokens[ix].text);
                if !alias_name.is_empty() {
                    alias = Some(alias_name);
                }
                ix += 1;
            }

            result.push((table_name, alias));
            expect_table = false;
        }

        result
    }

    fn referenced_tables_from_table_refs(table_refs: &[(String, Option<String>)]) -> Vec<String> {
        let mut result = Vec::new();
        let mut seen = BTreeSet::new();
        for (table, _) in table_refs {
            let key = table.to_ascii_lowercase();
            if seen.insert(key) {
                result.push(table.clone());
            }
        }
        result
    }

    fn alias_map_from_table_refs(
        table_refs: &[(String, Option<String>)],
    ) -> HashMap<String, String> {
        let mut alias_to_table = HashMap::new();
        for (table, alias) in table_refs {
            let table_key = table.to_ascii_lowercase();
            alias_to_table
                .entry(table_key)
                .or_insert_with(|| table.clone());

            if let Some(alias) = alias {
                let alias_key = alias.to_ascii_lowercase();
                alias_to_table
                    .entry(alias_key)
                    .or_insert_with(|| table.clone());
            }
        }

        alias_to_table
    }

    fn qualifier_before_offset(tokens: &[SqlToken], byte_offset: usize) -> Option<String> {
        let dot_ix = tokens
            .iter()
            .enumerate()
            .rev()
            .find(|(_, token)| token.end <= byte_offset && token.text == ".")
            .map(|(ix, _)| ix)?;

        let qualifier = tokens[..dot_ix]
            .iter()
            .rev()
            .find(|token| token.end <= tokens[dot_ix].start && Self::is_identifier_token(token))?;

        let qualifier = Self::normalize_identifier(&qualifier.text);
        if qualifier.is_empty() {
            None
        } else {
            Some(qualifier)
        }
    }

    fn cache_key(database: &str, table: &str) -> String {
        format!(
            "{}::{}",
            database.to_ascii_lowercase(),
            table.to_ascii_lowercase()
        )
    }

    fn merge_columns(target: &mut Vec<String>, values: impl IntoIterator<Item = String>) {
        let mut seen = BTreeSet::new();
        for value in target.iter() {
            seen.insert(value.to_ascii_lowercase());
        }

        for value in values {
            let key = value.to_ascii_lowercase();
            if seen.insert(key) {
                target.push(value);
            }
        }
    }

    fn columns_for_referenced_tables(
        &self,
        database: Option<&str>,
        server_id: &str,
        selected_table: Option<&str>,
        selected_table_columns: &[String],
        referenced_tables: &[String],
    ) -> Vec<String> {
        let Some(database) = database else {
            return selected_table_columns.to_vec();
        };

        if referenced_tables.is_empty() {
            return selected_table_columns.to_vec();
        }

        let mut result = Vec::new();
        let manager = crate::connection::get_connection_manager();
        let pool = manager.get_pool(server_id);

        for table in referenced_tables {
            if let Some(selected_table) = selected_table
                && selected_table.eq_ignore_ascii_case(table)
                && !selected_table_columns.is_empty()
            {
                let key = Self::cache_key(database, table);
                self.column_cache
                    .borrow_mut()
                    .insert(key, selected_table_columns.to_vec());
                Self::merge_columns(&mut result, selected_table_columns.iter().cloned());
                continue;
            }

            let key = Self::cache_key(database, table);
            if let Some(cached) = self.column_cache.borrow().get(&key).cloned() {
                Self::merge_columns(&mut result, cached);
                continue;
            }

            let Some(pool) = pool.as_ref() else {
                continue;
            };

            if let Ok(columns) = manager.get_columns(pool, database, table) {
                let column_names = columns
                    .into_iter()
                    .map(|column| column.name)
                    .collect::<Vec<_>>();
                self.column_cache
                    .borrow_mut()
                    .insert(key, column_names.clone());
                Self::merge_columns(&mut result, column_names);
            }
        }

        result
    }

    fn context_from_ancestor_kinds(mut node: Option<Node<'_>>) -> Option<CompletionContextKind> {
        while let Some(current) = node {
            let kind = current.kind();

            if matches!(
                kind,
                "from"
                    | "join"
                    | "cross_join"
                    | "lateral_join"
                    | "lateral_cross_join"
                    | "update"
                    | "insert"
                    | "insert_replace"
                    | "create_table"
                    | "alter_table"
                    | "drop_table"
                    | "truncate_table"
                    | "rename_table"
                    | "keyword_from"
                    | "keyword_join"
                    | "keyword_into"
                    | "keyword_update"
                    | "keyword_table"
                    | "keyword_describe"
            ) {
                return Some(CompletionContextKind::Tables);
            }

            if matches!(
                kind,
                "select"
                    | "select_expression"
                    | "where"
                    | "on"
                    | "having"
                    | "group_by"
                    | "order_by"
                    | "set"
                    | "column"
                    | "ordered_columns"
                    | "keyword_select"
                    | "keyword_where"
                    | "keyword_on"
                    | "keyword_having"
                    | "keyword_group"
                    | "keyword_order"
                    | "keyword_set"
            ) {
                return Some(CompletionContextKind::Columns);
            }

            node = current.parent();
        }

        None
    }

    fn analyze_context(&self, text: &str, start: usize) -> CompletionAnalysis {
        let Some((tree, tokens)) = self.parse_tree_and_tokens(text) else {
            return CompletionAnalysis::default();
        };

        let table_refs = Self::table_references_before_offset(&tokens, start);
        let referenced_tables = Self::referenced_tables_from_table_refs(&table_refs);
        let alias_to_table = Self::alias_map_from_table_refs(&table_refs);
        let qualifier = Self::qualifier_before_offset(&tokens, start);

        if let Some(previous) = Self::previous_token(&tokens, start) {
            if previous.text == "." {
                return CompletionAnalysis {
                    context_kind: CompletionContextKind::Columns,
                    referenced_tables,
                    alias_to_table,
                    qualifier,
                };
            }
        }

        if !text.is_empty() {
            let anchor = if start > 0 {
                Self::previous_char_boundary(text, start)
                    .map(|(ix, _)| ix)
                    .unwrap_or(0)
            } else {
                0
            };

            let end = text[anchor..]
                .chars()
                .next()
                .map(|ch| anchor + ch.len_utf8())
                .unwrap_or(anchor);

            if end > anchor {
                let node = tree
                    .root_node()
                    .named_descendant_for_byte_range(anchor, end);
                if let Some(context) = Self::context_from_ancestor_kinds(node) {
                    return CompletionAnalysis {
                        context_kind: context,
                        referenced_tables,
                        alias_to_table,
                        qualifier,
                    };
                }
            }
        }

        if let Some(keyword) = Self::previous_keyword(&tokens, start) {
            if TABLE_CONTEXT_KEYWORDS.contains(&keyword.as_str()) {
                return CompletionAnalysis {
                    context_kind: CompletionContextKind::Tables,
                    referenced_tables,
                    alias_to_table,
                    qualifier,
                };
            }

            if COLUMN_CONTEXT_KEYWORDS.contains(&keyword.as_str()) {
                return CompletionAnalysis {
                    context_kind: CompletionContextKind::Columns,
                    referenced_tables,
                    alias_to_table,
                    qualifier,
                };
            }
        }

        CompletionAnalysis {
            context_kind: CompletionContextKind::Mixed,
            referenced_tables,
            alias_to_table,
            qualifier,
        }
    }

    fn filtered<'a>(values: impl Iterator<Item = &'a String>, prefix: &str) -> Vec<String> {
        let prefix_lower = prefix.to_ascii_lowercase();
        values
            .filter(|item| item.to_ascii_lowercase().starts_with(&prefix_lower))
            .cloned()
            .collect()
    }

    fn make_completion_items(
        rope: &Rope,
        start: usize,
        end: usize,
        kind: CompletionItemKind,
        values: impl IntoIterator<Item = String>,
    ) -> Vec<CompletionItem> {
        let start_pos = rope.offset_to_position(start);
        let end_pos = rope.offset_to_position(end);

        values
            .into_iter()
            .map(|value| CompletionItem {
                label: value.clone(),
                kind: Some(kind),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                    range: lsp_types::Range {
                        start: start_pos,
                        end: end_pos,
                    },
                    new_text: value,
                })),
                ..Default::default()
            })
            .collect()
    }
}

impl CompletionProvider for SqlCompletionProvider {
    fn completions(
        &self,
        rope: &Rope,
        offset: usize,
        _trigger: CompletionContext,
        _window: &mut Window,
        cx: &mut Context<InputState>,
    ) -> Task<Result<CompletionResponse>> {
        let text = rope.to_string();
        let (start, end, prefix) = Self::current_prefix(&text, offset);
        let analysis = self.analyze_context(&text, start);
        let context_kind = analysis.context_kind;

        let state = self.server_state.read(cx);
        let server_id = state.server_id().to_string();
        let current_database = state.current_database().cloned();
        let current_table = state.current_table().cloned();
        let table_names = state
            .tables()
            .iter()
            .map(|table| table.name.clone())
            .collect::<Vec<_>>();
        let selected_table_columns = state
            .columns()
            .iter()
            .map(|column| column.name.clone())
            .collect::<Vec<_>>();

        let mut column_tables = analysis.referenced_tables.clone();
        if let Some(qualifier) = analysis.qualifier.as_ref() {
            let qualifier_key = qualifier.to_ascii_lowercase();
            if let Some(table) = analysis.alias_to_table.get(&qualifier_key) {
                column_tables = vec![table.clone()];
            } else if let Some(selected_table) = current_table.as_deref() {
                if selected_table.eq_ignore_ascii_case(qualifier) {
                    column_tables = vec![selected_table.to_string()];
                } else {
                    column_tables.clear();
                }
            } else {
                column_tables.clear();
            }
        }

        let mut column_names = self.columns_for_referenced_tables(
            current_database.as_deref(),
            &server_id,
            current_table.as_deref(),
            &selected_table_columns,
            &column_tables,
        );
        if column_names.is_empty() && analysis.qualifier.is_none() {
            column_names = selected_table_columns;
        }

        let mut items = Vec::new();

        if matches!(context_kind, CompletionContextKind::Mixed) {
            let keyword_values = SQL_KEYWORDS
                .iter()
                .map(|keyword| keyword.to_string())
                .collect::<Vec<_>>();
            let keyword_filtered = Self::filtered(keyword_values.iter(), &prefix);
            items.extend(Self::make_completion_items(
                rope,
                start,
                end,
                CompletionItemKind::KEYWORD,
                keyword_filtered,
            ));
        }

        if matches!(
            context_kind,
            CompletionContextKind::Tables | CompletionContextKind::Mixed
        ) {
            let table_filtered = Self::filtered(table_names.iter(), &prefix);
            items.extend(Self::make_completion_items(
                rope,
                start,
                end,
                CompletionItemKind::STRUCT,
                table_filtered,
            ));
        }

        if matches!(
            context_kind,
            CompletionContextKind::Columns | CompletionContextKind::Mixed
        ) {
            let column_filtered = Self::filtered(column_names.iter(), &prefix);
            items.extend(Self::make_completion_items(
                rope,
                start,
                end,
                CompletionItemKind::FIELD,
                column_filtered,
            ));
        }

        // Deduplicate by label while preserving order preference (keywords/tables/columns above).
        let mut seen = BTreeSet::new();
        items.retain(|item| seen.insert(item.label.clone()));

        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    fn is_completion_trigger(
        &self,
        _offset: usize,
        new_text: &str,
        _cx: &mut Context<InputState>,
    ) -> bool {
        new_text
            .chars()
            .all(|ch| Self::is_ident_char(ch) || ch == '.')
    }
}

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
        let default_language = Language::from_str(QUERY_LANGUAGE);
        let completion_provider = Rc::new(SqlCompletionProvider::new(server_state.clone()));
        let query_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .code_editor(default_language.name())
                .line_number(true)
                .indent_guides(true)
                .searchable(true)
                .soft_wrap(true)
                .tab_size(TabSize {
                    tab_size: QUERY_EDITOR_TAB_SIZE,
                    hard_tabs: false,
                });
            input.lsp.completion_provider = Some(completion_provider.clone());
            input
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
        subscriptions.push(cx.subscribe(&query_input, |this, _state, event, cx| {
            if let InputEvent::PressEnter { secondary: true } = event {
                this.execute_query(cx);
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

    fn render_input(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .p_2()
            .child(
                div()
                    .w_full()
                    .h(px(QUERY_EDITOR_MIN_HEIGHT))
                    .border_1()
                    .rounded_md()
                    .border_color(cx.theme().border)
                    .overflow_hidden()
                    .child(
                        Input::new(&self.query_input)
                            .w_full()
                            .h_full()
                            .p_0()
                            .appearance(false)
                            .focus_bordered(false),
                    ),
            )
            .child(
                Label::new("Example: SELECT * FROM table_name LIMIT 100;")
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .px_1()
                    .pt_1(),
            )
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
