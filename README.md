# mysql-gpui

A native MySQL client built with Rust, [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), and `sqlx`.

`mysql-gpui` focuses on fast local workflows:
- manage saved MySQL connections
- browse databases and tables
- inspect table structure (columns, indexes)
- query data with filtering and pagination
- run ad-hoc SQL and view results

## Features

- Native desktop UI (GPUI)
- Saved server profiles (`servers.toml`)
- Table browser with type badges (Table/View)
- Data tab:
  - paginated table reads
  - per-column filtering (`=`, `!=`, `LIKE`, `NOT LIKE`, `>`, `<`, `IS NULL`, `IS NOT NULL`)
  - row multi-select and delete by primary key
  - column resize and horizontal scrolling
- Structure tab:
  - column metadata
  - index metadata
- Query editor:
  - execute SQL
  - result grid for read queries
  - affected-row summary for write queries
- English and Chinese locale support (`locales/en.toml`, `locales/zh.toml`)
- Theme and font-size preferences persisted locally

## Tech Stack

- Rust (Edition 2024)
- GPUI + gpui-component
- sqlx (MySQL, Tokio runtime)
- TOML-based local config

## Requirements

- Rust toolchain (latest stable recommended)
- A reachable MySQL-compatible server

## Quick Start

```bash
cargo run
```

For better runtime performance:

```bash
cargo run --release
```

Build binary only:

```bash
cargo build --release
```

## Usage

1. Open the app.
2. Create a server in the sidebar/home view:
   - Name, Host, Port, Username, Password, Database
3. Select the server to connect and load tables.
4. Open a table tab:
   - `Data` for rows and filters
   - `Structure` for schema details
5. Open the `Query` tab to run SQL manually.

## Keyboard Shortcuts

- `Cmd+F` / `Ctrl+F`: Toggle filter panel (table data view)
- `Delete` / `Backspace`: Delete selected rows (table data view)
- `Cmd+Q` (macOS) / `Alt+F4` (non-macOS): Quit

## Configuration and Storage

The app stores data in the OS-specific user config directory (resolved via `directories::ProjectDirs`).

Files created there:
- `mysql-gpui.toml` (window/theme/locale/font preferences)
- `servers.toml` (saved connection profiles)

The startup log prints the resolved `config_dir` path.

## Logging

Logging is enabled via `tracing` and defaults to `INFO` level.

## Notes / Current Scope

- This is currently a desktop UI app (no CLI interface).
- Query/filter SQL is assembled for interactive client usage; do not expose this app directly as a multi-tenant service.
- Large tables can still be expensive to render in debug builds; prefer `--release` when profiling UX performance.

## License

Apache-2.0
