use gpui::{AssetSource, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets/"]
#[include = "*.svg"]
#[include = "*.png"]
pub struct CustomAssets;

/// Combined asset source that first looks in gpui-component-assets, then falls back to custom assets
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        // First try gpui-component-assets (for IconName icons)
        if let Ok(result) = gpui_component_assets::Assets.load(path) {
            if result.is_some() {
                return Ok(result);
            }
        }

        // Fall back to custom assets
        CustomAssets::get(path)
            .map(|f| Some(f.data))
            .ok_or_else(|| anyhow::anyhow!("Asset not found: {}", path))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        // Combine lists from both sources
        let mut items: Vec<SharedString> =
            gpui_component_assets::Assets.list(path).unwrap_or_default();

        items.extend(
            CustomAssets::iter()
                .filter(|p| p.starts_with(path))
                .map(|p| p.into()),
        );

        Ok(items)
    }
}
