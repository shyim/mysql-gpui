use crate::states::GlobalStore;
use gpui::{App, SharedString};
use rust_i18n::t;

pub fn i18n_common(cx: &App, key: &str) -> SharedString {
    let locale = cx.global::<GlobalStore>().read(cx).locale();
    t!(format!("common.{key}"), locale = locale).into()
}

pub fn i18n_sidebar(cx: &App, key: &str) -> SharedString {
    let locale = cx.global::<GlobalStore>().read(cx).locale();
    t!(format!("sidebar.{key}"), locale = locale).into()
}

pub fn i18n_servers(cx: &App, key: &str) -> SharedString {
    let locale = cx.global::<GlobalStore>().read(cx).locale();
    t!(format!("servers.{key}"), locale = locale).into()
}

pub fn i18n_database(cx: &App, key: &str) -> SharedString {
    let locale = cx.global::<GlobalStore>().read(cx).locale();
    t!(format!("database.{key}"), locale = locale).into()
}

pub fn i18n_query(cx: &App, key: &str) -> SharedString {
    let locale = cx.global::<GlobalStore>().read(cx).locale();
    t!(format!("query.{key}"), locale = locale).into()
}

pub fn i18n_table(cx: &App, key: &str) -> SharedString {
    let locale = cx.global::<GlobalStore>().read(cx).locale();
    t!(format!("table.{key}"), locale = locale).into()
}
