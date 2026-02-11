use crate::connection::{
    ColumnInfo, ForeignKeyInfo, IndexInfo, MySqlServer, QueryResult, TableInfo,
};
use crate::connection::queries;
use crate::error::Error;
use dashmap::DashMap;
use sqlx::mysql::{MySqlPool, MySqlPoolOptions};
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Runtime;

type Result<T, E = Error> = std::result::Result<T, E>;

static CONNECTION_MANAGER: std::sync::OnceLock<ConnectionManager> = std::sync::OnceLock::new();

pub fn get_connection_manager() -> &'static ConnectionManager {
    CONNECTION_MANAGER.get_or_init(ConnectionManager::new)
}

pub struct ConnectionManager {
    pools: DashMap<String, Arc<MySqlPool>>,
    runtime: Runtime,
}

impl ConnectionManager {
    pub fn new() -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("Failed to create Tokio runtime");
        
        Self {
            pools: DashMap::new(),
            runtime,
        }
    }

    pub fn connect(&self, server: &MySqlServer) -> Result<Arc<MySqlPool>> {
        if let Some(pool) = self.pools.get(&server.id) {
            return Ok(pool.clone());
        }

        let connection_string = server.connection_string();
        let server_id = server.id.clone();
        
        // Run the SQLx connection in the Tokio runtime using block_on
        let pool = self.runtime.block_on(async {
            MySqlPoolOptions::new()
                .max_connections(5)
                .acquire_timeout(Duration::from_secs(10))
                .connect(&connection_string)
                .await
        })?;

        let pool = Arc::new(pool);
        self.pools.insert(server_id, pool.clone());
        Ok(pool)
    }

    pub fn get_pool(&self, server_id: &str) -> Option<Arc<MySqlPool>> {
        self.pools.get(server_id).map(|p| p.clone())
    }

    pub fn get_tables(&self, pool: &MySqlPool, database: &str) -> Result<Vec<TableInfo>> {
        self.runtime.block_on(queries::get_tables(pool, database))
    }

    pub fn get_columns(&self, pool: &MySqlPool, database: &str, table: &str) -> Result<Vec<ColumnInfo>> {
        self.runtime.block_on(queries::get_columns(pool, database, table))
    }

    pub fn get_indexes(&self, pool: &MySqlPool, database: &str, table: &str) -> Result<Vec<IndexInfo>> {
        self.runtime.block_on(queries::get_indexes(pool, database, table))
    }

    pub fn get_foreign_keys(&self, pool: &MySqlPool, database: &str, table: &str) -> Result<Vec<ForeignKeyInfo>> {
        self.runtime.block_on(queries::get_foreign_keys(pool, database, table))
    }

    pub fn delete_rows(
        &self,
        pool: &MySqlPool,
        database: &str,
        table: &str,
        pk_values: &[Vec<(String, String)>],
        column_types: &std::collections::HashMap<String, String>,
    ) -> Result<u64> {
        self.runtime
            .block_on(queries::delete_rows(pool, database, table, pk_values, column_types))
    }

    pub fn execute_query(&self, pool: &MySqlPool, query: &str) -> Result<QueryResult> {
        self.runtime.block_on(queries::execute_query(pool, query))
    }

    pub fn get_filtered_table_data(&self, pool: &MySqlPool, database: &str, table: &str, where_clause: &str, limit: u32, offset: u32) -> Result<QueryResult> {
        self.runtime.block_on(queries::get_filtered_table_data(pool, database, table, where_clause, limit, offset))
    }
}

impl Default for ConnectionManager {
    fn default() -> Self {
        Self::new()
    }
}
