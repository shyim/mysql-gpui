use crate::connection::{
    get_connection_manager, save_servers, MySqlServer,
    DatabaseInfo, TableInfo, ColumnInfo, IndexInfo, ForeignKeyInfo, QueryResult,
};
use gpui::{Context, EventEmitter, SharedString};
use tracing::{error, info};

#[derive(Debug, Clone)]
pub enum ServerEvent {
    ServerSelected(SharedString),
    ServerListUpdated,
    ConnectionEstablished(SharedString),
    ConnectionFailed(SharedString, String),
    DatabasesLoaded(Vec<DatabaseInfo>),
    TablesLoaded(String, Vec<TableInfo>),
    ColumnsLoaded(String, String, Vec<ColumnInfo>),
    IndexesLoaded(String, String, Vec<IndexInfo>),
    ForeignKeysLoaded(String, String, Vec<ForeignKeyInfo>),
    QueryExecuted(QueryResult),
    QueryFailed(String),
    TableDataLoaded(String, String, QueryResult),
}

#[derive(Debug, Clone, Default)]
pub struct ServerState {
    servers: Option<Vec<MySqlServer>>,
    current_server_id: String,
    pub current_database: Option<String>,
    current_table: Option<String>,
    databases: Vec<DatabaseInfo>,
    tables: Vec<TableInfo>,
    columns: Vec<ColumnInfo>,
    indexes: Vec<IndexInfo>,
    is_connecting: bool,
    last_error: Option<String>,
}

impl EventEmitter<ServerEvent> for ServerState {}

impl ServerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_servers(&mut self, servers: Vec<MySqlServer>) {
        self.servers = Some(servers);
    }

    pub fn servers(&self) -> Option<&Vec<MySqlServer>> {
        self.servers.as_ref()
    }

    pub fn server(&self, id: &str) -> Option<&MySqlServer> {
        self.servers.as_ref()?.iter().find(|s| s.id == id)
    }

    pub fn server_id(&self) -> &str {
        &self.current_server_id
    }

    pub fn current_database(&self) -> Option<&String> {
        self.current_database.as_ref()
    }

    pub fn current_table(&self) -> Option<&String> {
        self.current_table.as_ref()
    }

    pub fn databases(&self) -> &[DatabaseInfo] {
        &self.databases
    }

    pub fn tables(&self) -> &[TableInfo] {
        &self.tables
    }

    pub fn columns(&self) -> &[ColumnInfo] {
        &self.columns
    }

    pub fn indexes(&self) -> &[IndexInfo] {
        &self.indexes
    }

    pub fn is_connecting(&self) -> bool {
        self.is_connecting
    }

    pub fn last_error(&self) -> Option<&String> {
        self.last_error.as_ref()
    }

    pub fn select(&mut self, server_id: SharedString, cx: &mut Context<Self>) {
        self.current_server_id = server_id.to_string();
        self.current_database = None;
        self.current_table = None;
        self.databases.clear();
        self.tables.clear();
        self.columns.clear();
        self.indexes.clear();
        self.last_error = None;
        cx.emit(ServerEvent::ServerSelected(server_id));
        cx.notify();
    }

    pub fn select_database(&mut self, database: String, cx: &mut Context<Self>) {
        self.current_database = Some(database);
        self.current_table = None;
        self.tables.clear();
        self.columns.clear();
        self.indexes.clear();
        cx.notify();
    }

    pub fn select_table(&mut self, table: String, cx: &mut Context<Self>) {
        self.current_table = Some(table);
        self.columns.clear();
        self.indexes.clear();
        cx.notify();
    }

    pub fn update_or_insert_server(&mut self, server: MySqlServer, cx: &mut Context<Self>) {
        let servers = self.servers.get_or_insert_with(Vec::new);
        
        let now = chrono::Utc::now().to_rfc3339();
        let mut server = server;
        
        if let Some(existing) = servers.iter_mut().find(|s| s.id == server.id) {
            server.updated_at = Some(now);
            *existing = server;
        } else {
            server.id = uuid::Uuid::new_v4().to_string();
            server.created_at = Some(now.clone());
            server.updated_at = Some(now);
            servers.push(server);
        }

        if let Err(e) = save_servers(servers) {
            error!(error = %e, "Failed to save servers");
        }
        
        cx.emit(ServerEvent::ServerListUpdated);
        cx.notify();
    }

    pub fn remove_server(&mut self, server_id: &str, cx: &mut Context<Self>) {
        if let Some(servers) = &mut self.servers {
            servers.retain(|s| s.id != server_id);
            if let Err(e) = save_servers(servers) {
                error!(error = %e, "Failed to save servers");
            }
        }
        
        if self.current_server_id == server_id {
            self.current_server_id.clear();
        }
        
        cx.emit(ServerEvent::ServerListUpdated);
        cx.notify();
    }

    pub fn set_connecting(&mut self, connecting: bool, cx: &mut Context<Self>) {
        self.is_connecting = connecting;
        cx.notify();
    }

    pub fn set_databases(&mut self, databases: Vec<DatabaseInfo>, cx: &mut Context<Self>) {
        self.databases = databases.clone();
        cx.emit(ServerEvent::DatabasesLoaded(databases));
        cx.notify();
    }

    pub fn set_tables(&mut self, database: String, tables: Vec<TableInfo>, cx: &mut Context<Self>) {
        self.tables = tables.clone();
        cx.emit(ServerEvent::TablesLoaded(database, tables));
        cx.notify();
    }

    pub fn set_columns(&mut self, database: String, table: String, columns: Vec<ColumnInfo>, cx: &mut Context<Self>) {
        self.columns = columns.clone();
        cx.emit(ServerEvent::ColumnsLoaded(database, table, columns));
        cx.notify();
    }

    pub fn set_indexes(&mut self, database: String, table: String, indexes: Vec<IndexInfo>, cx: &mut Context<Self>) {
        self.indexes = indexes.clone();
        cx.emit(ServerEvent::IndexesLoaded(database, table, indexes));
        cx.notify();
    }

    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.last_error = error;
        cx.notify();
    }
}

type ConnectResult = Result<(String, String, Vec<TableInfo>), (String, String)>;

pub fn connect_to_server(state: &mut ServerState, cx: &mut Context<ServerState>) {
    let server_id = state.server_id().to_string();
    let server = state.server(&server_id).cloned();
    
    let Some(server) = server else {
        return;
    };

    let database = server.database.clone().unwrap_or_default();
    if database.is_empty() {
        error!("No database configured for server");
        return;
    }

    state.set_connecting(true, cx);
    state.current_database = Some(database.clone());

    cx.spawn(async move |handle, cx| {
        let result: ConnectResult = std::thread::spawn(move || {
            let manager = get_connection_manager();
            
            match manager.connect(&server) {
                Ok(pool) => {
                    info!(server_id = %server.id, database = %database, "Connected to MySQL server");
                    
                    match manager.get_tables(&pool, &database) {
                        Ok(tables) => Ok((server.id.clone(), database, tables)),
                        Err(e) => Err((server.id.clone(), e.to_string()))
                    }
                }
                Err(e) => {
                    error!(error = %e, server_id = %server.id, "Failed to connect to MySQL server");
                    Err((server.id.clone(), e.to_string()))
                }
            }
        }).join().unwrap_or_else(|_| Err(("".to_string(), "Thread panicked".to_string())));

        let _ = handle.update(cx, |state, cx| {
            state.set_connecting(false, cx);
            match result {
                Ok((server_id, database, tables)) => {
                    state.set_tables(database, tables, cx);
                    cx.emit(ServerEvent::ConnectionEstablished(server_id.into()));
                }
                Err((server_id, error)) => {
                    state.set_error(Some(error.clone()), cx);
                    cx.emit(ServerEvent::ConnectionFailed(server_id.into(), error));
                }
            }
        });
    }).detach();
}

type ColumnsResult = (
    String,
    String,
    Result<Vec<ColumnInfo>, crate::error::Error>,
    Result<Vec<IndexInfo>, crate::error::Error>,
    Result<Vec<ForeignKeyInfo>, crate::error::Error>,
);

pub fn load_columns(state: &ServerState, database: String, table: String, cx: &mut Context<ServerState>) {
    let server_id = state.server_id().to_string();
    let db = database.clone();
    let tbl = table.clone();
    
    cx.spawn(async move |handle, cx| {
        let result: ColumnsResult = std::thread::spawn(move || {
            let manager = get_connection_manager();
            
            if let Some(pool) = manager.get_pool(&server_id) {
                let columns = manager.get_columns(&pool, &db, &tbl);
                let indexes = manager.get_indexes(&pool, &db, &tbl);
                let foreign_keys = manager.get_foreign_keys(&pool, &db, &tbl);
                (db, tbl, columns, indexes, foreign_keys)
            } else {
                let err = || crate::error::Error::Connection("No pool".into());
                (db, tbl, Err(err()), Err(err()), Err(err()))
            }
        }).join().unwrap_or_else(|_| {
            let err = || crate::error::Error::Connection("Thread panicked".into());
            (database.clone(), table.clone(), Err(err()), Err(err()), Err(err()))
        });

        let _ = handle.update(cx, |state, cx| {
            let (database, table, columns, indexes, foreign_keys) = result;
            match columns {
                Ok(columns) => {
                    state.set_columns(database.clone(), table.clone(), columns, cx);
                }
                Err(e) => {
                    error!(error = %e, "Failed to load columns");
                    state.set_error(Some(e.to_string()), cx);
                }
            }
            
            match indexes {
                Ok(indexes) => {
                    state.set_indexes(database.clone(), table.clone(), indexes, cx);
                }
                Err(e) => {
                    error!(error = %e, "Failed to load indexes");
                }
            }

            match foreign_keys {
                Ok(fks) => {
                    cx.emit(ServerEvent::ForeignKeysLoaded(database, table, fks));
                }
                Err(e) => {
                    error!(error = %e, "Failed to load foreign keys");
                }
            }
        });
    }).detach();
}

type QueryExecResult = Result<QueryResult, crate::error::Error>;

pub fn run_query(state: &ServerState, query: String, cx: &mut Context<ServerState>) {
    let server_id = state.server_id().to_string();
    
    cx.spawn(async move |handle, cx| {
        let result: QueryExecResult = std::thread::spawn(move || {
            let manager = get_connection_manager();
            
            if let Some(pool) = manager.get_pool(&server_id) {
                manager.execute_query(&pool, &query)
            } else {
                Err(crate::error::Error::Connection("No pool".into()))
            }
        }).join().unwrap_or_else(|_| Err(crate::error::Error::Connection("Thread panicked".into())));

        let _ = handle.update(cx, |_state, cx| {
            match result {
                Ok(result) => {
                    cx.emit(ServerEvent::QueryExecuted(result));
                }
                Err(e) => {
                    error!(error = %e, "Failed to execute query");
                    cx.emit(ServerEvent::QueryFailed(e.to_string()));
                }
            }
        });
    }).detach();
}

type TableDataResult = Result<(String, String, QueryResult), String>;

pub fn load_table_data(
    state: &ServerState,
    database: String,
    table: String,
    limit: u32,
    offset: u32,
    cx: &mut Context<ServerState>,
) {
    load_filtered_table_data(state, database, table, String::new(), limit, offset, cx);
}

pub fn load_filtered_table_data(
    state: &ServerState,
    database: String,
    table: String,
    where_clause: String,
    limit: u32,
    offset: u32,
    cx: &mut Context<ServerState>,
) {
    let server_id = state.server_id().to_string();
    let db = database.clone();
    let tbl = table.clone();
    
    info!(database = %db, table = %tbl, where_clause = %where_clause, limit = %limit, offset = %offset, "load_filtered_table_data called");
    
    cx.spawn(async move |handle, cx| {
        info!("load_filtered_table_data: spawn started");
        
        let result: TableDataResult = std::thread::spawn(move || {
            info!("load_filtered_table_data: thread started");
            let manager = get_connection_manager();
            
            if let Some(pool) = manager.get_pool(&server_id) {
                info!("load_filtered_table_data: got pool, executing query");
                match manager.get_filtered_table_data(&pool, &db, &tbl, &where_clause, limit, offset) {
                    Ok(result) => {
                        info!(rows = %result.rows.len(), "load_filtered_table_data: query success");
                        Ok((db, tbl, result))
                    }
                    Err(e) => {
                        error!(error = %e, "load_filtered_table_data: query failed");
                        Err(e.to_string())
                    }
                }
            } else {
                error!("load_filtered_table_data: no connection pool");
                Err("No connection pool".to_string())
            }
        }).join().unwrap_or_else(|_| Err("Thread panicked".to_string()));

        info!("load_filtered_table_data: thread joined, updating UI");
        
        let _ = handle.update(cx, |_state, cx| {
            info!("load_filtered_table_data: inside update");
            match result {
                Ok((database, table, result)) => {
                    info!(database = %database, table = %table, "load_filtered_table_data: emitting TableDataLoaded");
                    cx.emit(ServerEvent::TableDataLoaded(database, table, result));
                }
                Err(e) => {
                    error!(error = %e, "Failed to load table data");
                    cx.emit(ServerEvent::QueryFailed(e));
                }
            }
        });
        
        info!("load_filtered_table_data: done");
    }).detach();
}
