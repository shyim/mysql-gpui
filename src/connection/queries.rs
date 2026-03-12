use crate::error::Error;
use serde::{Deserialize, Serialize};
use sqlx::mysql::{MySqlPool, MySqlRow};
use sqlx::{Column, Row, TypeInfo, ValueRef};

type Result<T, E = Error> = std::result::Result<T, E>;

fn decode_text_by_name(row: &MySqlRow, name: &str) -> std::result::Result<String, sqlx::Error> {
    row.try_get::<String, _>(name).or_else(|_| {
        row.try_get::<Vec<u8>, _>(name)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    })
}

fn decode_text_by_index(
    row: &MySqlRow,
    index: usize,
) -> std::result::Result<String, sqlx::Error> {
    row.try_get::<String, _>(index).or_else(|_| {
        row.try_get::<Vec<u8>, _>(index)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    })
}

fn is_binary_type(type_name: &str) -> bool {
    matches!(
        type_name.to_uppercase().as_str(),
        "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB" | "VARBINARY" | "BINARY"
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseInfo {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableInfo {
    pub name: String,
    pub table_type: String,
    pub engine: Option<String>,
    pub rows: Option<i64>,
    pub data_length: Option<i64>,
    pub create_time: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub column_type: String,
    pub is_nullable: bool,
    pub column_key: String,
    pub column_default: Option<String>,
    pub extra: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexInfo {
    pub name: String,
    pub column_name: String,
    pub non_unique: bool,
    pub index_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForeignKeyInfo {
    /// Constraint name
    pub constraint_name: String,
    /// Columns in the current table (ordered by ordinal position)
    pub columns: Vec<String>,
    /// Referenced database (schema)
    pub referenced_database: String,
    /// Referenced table
    pub referenced_table: String,
    /// Referenced columns (same order as columns)
    pub referenced_columns: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub column_types: Vec<String>,
    /// Primary key column names
    pub primary_key_columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub affected_rows: u64,
    pub execution_time_ms: u128,
}

/// Delete rows by primary key values.
/// `pk_columns`: primary key column names
/// `pk_values`: Vec of rows, each row is a Vec of (column_name, value) pairs
/// `column_types`: column types for binary detection
pub async fn delete_rows(
    pool: &MySqlPool,
    database: &str,
    table: &str,
    pk_values: &[Vec<(String, String)>],
    column_types: &std::collections::HashMap<String, String>,
) -> Result<u64> {
    let mut total_affected = 0u64;

    for row_pks in pk_values {
        let conditions: Vec<String> = row_pks
            .iter()
            .map(|(col, val)| {
                let col_type = column_types.get(col).map(|s| s.as_str()).unwrap_or("");
                let is_binary = matches!(
                    col_type,
                    "binary" | "varbinary" | "blob" | "tinyblob" | "mediumblob" | "longblob"
                );
                if is_binary {
                    let hex = val.trim_start_matches("0x").trim_start_matches("0X");
                    format!("`{}` = 0x{}", col, hex)
                } else {
                    let escaped = val.replace('\'', "''");
                    format!("`{}` = '{}'", col, escaped)
                }
            })
            .collect();

        let query = format!(
            "DELETE FROM `{}`.`{}` WHERE {} LIMIT 1",
            database,
            table,
            conditions.join(" AND ")
        );

        let result = sqlx::query(&query).execute(pool).await?;
        total_affected += result.rows_affected();
    }

    Ok(total_affected)
}


pub async fn get_tables(pool: &MySqlPool, database: &str) -> Result<Vec<TableInfo>> {
    let query = format!(
        r#"
        SELECT 
            TABLE_NAME as name,
            TABLE_TYPE as table_type,
            ENGINE as engine,
            TABLE_ROWS as `rows`,
            DATA_LENGTH as data_length,
            CREATE_TIME as create_time
        FROM information_schema.TABLES 
        WHERE TABLE_SCHEMA = '{}'
        ORDER BY TABLE_NAME
        "#,
        database
    );

    let rows = sqlx::query(&query)
        .fetch_all(pool)
        .await?;

    let tables = rows
        .iter()
        .map(|row| {
            Ok(TableInfo {
                name: decode_text_by_name(row, "name")?,
                table_type: decode_text_by_name(row, "table_type")?,
                engine: decode_text_by_name(row, "engine").ok(),
                rows: row.try_get::<i64, _>("rows").ok(),
                data_length: row.try_get::<i64, _>("data_length").ok(),
                create_time: decode_text_by_name(row, "create_time").ok(),
            })
        })
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?;

    Ok(tables)
}

pub async fn get_columns(pool: &MySqlPool, database: &str, table: &str) -> Result<Vec<ColumnInfo>> {
    let query = format!(
        r#"
        SELECT 
            COLUMN_NAME as name,
            DATA_TYPE as data_type,
            COLUMN_TYPE as column_type,
            IS_NULLABLE as is_nullable,
            COLUMN_KEY as column_key,
            COLUMN_DEFAULT as column_default,
            EXTRA as extra
        FROM information_schema.COLUMNS 
        WHERE TABLE_SCHEMA = '{}' AND TABLE_NAME = '{}'
        ORDER BY ORDINAL_POSITION
        "#,
        database, table
    );

    let rows = sqlx::query(&query)
        .fetch_all(pool)
        .await?;

    let columns = rows
        .iter()
        .map(|row| {
            Ok(ColumnInfo {
                name: decode_text_by_name(row, "name")?,
                data_type: decode_text_by_name(row, "data_type")?,
                column_type: decode_text_by_name(row, "column_type")?,
                is_nullable: decode_text_by_name(row, "is_nullable")? == "YES",
                column_key: decode_text_by_name(row, "column_key")?,
                column_default: decode_text_by_name(row, "column_default").ok(),
                extra: decode_text_by_name(row, "extra")?,
            })
        })
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?;

    Ok(columns)
}

pub async fn get_indexes(pool: &MySqlPool, database: &str, table: &str) -> Result<Vec<IndexInfo>> {
    let query = format!(
        r#"
        SELECT 
            INDEX_NAME as name,
            COLUMN_NAME as column_name,
            NON_UNIQUE as non_unique,
            INDEX_TYPE as index_type
        FROM information_schema.STATISTICS 
        WHERE TABLE_SCHEMA = '{}' AND TABLE_NAME = '{}'
        ORDER BY INDEX_NAME, SEQ_IN_INDEX
        "#,
        database, table
    );

    let rows = sqlx::query(&query)
        .fetch_all(pool)
        .await?;

    let indexes = rows
        .iter()
        .map(|row| {
            Ok(IndexInfo {
                name: decode_text_by_name(row, "name")?,
                column_name: decode_text_by_name(row, "column_name")?,
                non_unique: row.get::<i64, _>("non_unique") != 0,
                index_type: decode_text_by_name(row, "index_type")?,
            })
        })
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?;

    Ok(indexes)
}

pub async fn get_foreign_keys(
    pool: &MySqlPool,
    database: &str,
    table: &str,
) -> Result<Vec<ForeignKeyInfo>> {
    let query = format!(
        r#"
        SELECT
            CONSTRAINT_NAME as constraint_name,
            COLUMN_NAME as column_name,
            REFERENCED_TABLE_SCHEMA as referenced_database,
            REFERENCED_TABLE_NAME as referenced_table,
            REFERENCED_COLUMN_NAME as referenced_column,
            ORDINAL_POSITION as ordinal_position
        FROM information_schema.KEY_COLUMN_USAGE
        WHERE TABLE_SCHEMA = '{}' AND TABLE_NAME = '{}'
          AND REFERENCED_TABLE_NAME IS NOT NULL
        ORDER BY CONSTRAINT_NAME, ORDINAL_POSITION
        "#,
        database, table
    );

    let rows = sqlx::query(&query).fetch_all(pool).await?;

    // Group rows by constraint name
    let mut map: std::collections::HashMap<String, ForeignKeyInfo> = std::collections::HashMap::new();
    for row in &rows {
        let constraint_name = decode_text_by_name(row, "constraint_name")?;
        let entry = map.entry(constraint_name.clone()).or_insert_with(|| ForeignKeyInfo {
            constraint_name: constraint_name.clone(),
            columns: Vec::new(),
            referenced_database: decode_text_by_name(row, "referenced_database")
                .unwrap_or_default(),
            referenced_table: decode_text_by_name(row, "referenced_table").unwrap_or_default(),
            referenced_columns: Vec::new(),
        });
        entry.columns.push(decode_text_by_name(row, "column_name")?);
        entry
            .referenced_columns
            .push(decode_text_by_name(row, "referenced_column")?);
    }

    Ok(map.into_values().collect())
}

pub async fn execute_query(pool: &MySqlPool, query: &str) -> Result<QueryResult> {
    let start = std::time::Instant::now();
    let trimmed = query.trim().to_uppercase();

    // Check if it's a SELECT query
    if trimmed.starts_with("SELECT") || trimmed.starts_with("SHOW") || trimmed.starts_with("DESCRIBE") || trimmed.starts_with("EXPLAIN") {
        let rows = sqlx::query(query)
            .fetch_all(pool)
            .await?;

        let execution_time_ms = start.elapsed().as_millis();

        if rows.is_empty() {
            return Ok(QueryResult {
                columns: vec![],
                column_types: vec![],
                primary_key_columns: vec![],
                rows: vec![],
                affected_rows: 0,
                execution_time_ms,
            });
        }

        // Get column names and types from first row
        let columns: Vec<String> = rows
            .first()
            .map(|row| {
                row.columns()
                    .iter()
                    .map(|col| col.name().to_string())
                    .collect()
            })
            .unwrap_or_default();
        
        let column_types: Vec<String> = rows
            .first()
            .map(|row| {
                row.columns()
                    .iter()
                    .map(|col| col.type_info().name().to_string())
                    .collect()
            })
            .unwrap_or_default();

        // Convert rows to string values
        let result_rows: Vec<Vec<String>> = rows
            .iter()
            .map(|row| {
                (0..columns.len())
                    .map(|i| {
                        row.try_get_raw(i)
                            .ok()
                            .and_then(|val| {
                                if val.is_null() {
                                    Some("NULL".to_string())
                                } else {
                                    // Try string first
                                    row.try_get::<String, _>(i).ok()
                                        // Try numeric types
                                        .or_else(|| row.try_get::<i64, _>(i).ok().map(|v| v.to_string()))
                                        .or_else(|| row.try_get::<i32, _>(i).ok().map(|v| v.to_string()))
                                        .or_else(|| row.try_get::<f64, _>(i).ok().map(|v| v.to_string()))
                                        .or_else(|| row.try_get::<bool, _>(i).ok().map(|v| v.to_string()))
                                        .or_else(|| {
                                            row.try_get::<Vec<u8>, _>(i).ok().map(|bytes| {
                                                if is_binary_type(column_types.get(i).map(|s| s.as_str()).unwrap_or("")) {
                                                    bytes.iter().map(|b| format!("{:02x}", b)).collect::<String>()
                                                } else {
                                                    String::from_utf8_lossy(&bytes).into_owned()
                                                }
                                            })
                                        })
                                        .or_else(|| Some("<unknown>".to_string()))
                                }
                            })
                            .unwrap_or_else(|| "NULL".to_string())
                    })
                    .collect()
            })
            .collect();

        Ok(QueryResult {
            columns,
            column_types,
            primary_key_columns: vec![],
            rows: result_rows,
            affected_rows: 0,
            execution_time_ms,
        })
    } else {
        // Execute non-SELECT query
        let result = sqlx::query(query)
            .execute(pool)
            .await?;

        let execution_time_ms = start.elapsed().as_millis();

        Ok(QueryResult {
            columns: vec![],
            column_types: vec![],
            primary_key_columns: vec![],
            rows: vec![],
            affected_rows: result.rows_affected(),
            execution_time_ms,
        })
    }
}

pub async fn get_filtered_table_data(
    pool: &MySqlPool,
    database: &str,
    table: &str,
    where_clause: &str,
    limit: u32,
    offset: u32,
) -> Result<QueryResult> {
    let start = std::time::Instant::now();
    
    // First, get column names, types and key info from information_schema
    let col_query = format!(
        r#"SELECT COLUMN_NAME, DATA_TYPE, COLUMN_KEY
           FROM information_schema.COLUMNS 
           WHERE TABLE_SCHEMA = '{}' AND TABLE_NAME = '{}'
           ORDER BY ORDINAL_POSITION"#,
        database, table
    );
    
    let col_rows = sqlx::query(&col_query)
        .fetch_all(pool)
        .await?;
    
    let columns: Vec<String> = col_rows
        .iter()
        .map(|row| decode_text_by_index(row, 0))
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?;
    
    let column_types: Vec<String> = col_rows
        .iter()
        .map(|row| decode_text_by_index(row, 1))
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()?;

    let primary_key_columns: Vec<String> = col_rows
        .iter()
        .filter_map(|row| {
            let key = decode_text_by_index(row, 2).ok()?;
            if key == "PRI" {
                decode_text_by_index(row, 0).ok()
            } else {
                None
            }
        })
        .collect();
    
    // Build query with optional WHERE clause
    let query = if where_clause.is_empty() {
        format!(
            "SELECT * FROM `{}`.`{}` LIMIT {} OFFSET {}",
            database, table, limit, offset
        )
    } else {
        format!(
            "SELECT * FROM `{}`.`{}` WHERE {} LIMIT {} OFFSET {}",
            database, table, where_clause, limit, offset
        )
    };
    
    let rows = sqlx::query(&query)
        .fetch_all(pool)
        .await?;
    
    let execution_time_ms = start.elapsed().as_millis();
    
    if rows.is_empty() {
        return Ok(QueryResult {
            columns,
            column_types,
            primary_key_columns,
            rows: vec![],
            affected_rows: 0,
            execution_time_ms,
        });
    }
    
    // Convert rows to string values
    let result_rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            (0..columns.len())
                .map(|i| {
                    row.try_get_raw(i)
                        .ok()
                        .and_then(|val| {
                            if val.is_null() {
                                Some("NULL".to_string())
                            } else {
                                row.try_get::<String, _>(i).ok()
                                    .or_else(|| row.try_get::<i64, _>(i).ok().map(|v| v.to_string()))
                                    .or_else(|| row.try_get::<i32, _>(i).ok().map(|v| v.to_string()))
                                    .or_else(|| row.try_get::<f64, _>(i).ok().map(|v| v.to_string()))
                                    .or_else(|| row.try_get::<bool, _>(i).ok().map(|v| v.to_string()))
                                    .or_else(|| {
                                        row.try_get::<Vec<u8>, _>(i).ok().map(|bytes| {
                                            if is_binary_type(column_types.get(i).map(|s| s.as_str()).unwrap_or("")) {
                                                bytes.iter().map(|b| format!("{:02x}", b)).collect::<String>()
                                            } else {
                                                String::from_utf8_lossy(&bytes).into_owned()
                                            }
                                        })
                                    })
                                    .or_else(|| Some("<unknown>".to_string()))
                            }
                        })
                        .unwrap_or_else(|| "NULL".to_string())
                })
                .collect()
        })
        .collect();
    
    Ok(QueryResult {
        columns,
        column_types,
        primary_key_columns,
        rows: result_rows,
        affected_rows: 0,
        execution_time_ms,
    })
}
