use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct Assets;

macro_rules! icon {
    ($path:literal) => {
        (
            concat!("icons/", $path, ".svg"),
            include_bytes!(concat!("../assets/icons/", $path, ".svg")).as_slice(),
        )
    };
}

const ICONS: &[(&str, &[u8])] = &[
    icon!("arrow-right"),
    icon!("check"),
    icon!("chevron-down"),
    icon!("circle-check"),
    icon!("close"),
    icon!("ellipsis"),
    icon!("folder-open"),
    icon!("info"),
    icon!("maximize"),
    icon!("minimize"),
    icon!("palette"),
    icon!("plus"),
    icon!("settings"),
    icon!("trash"),
    icon!("triangle-alert"),
    icon!("x"),
];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        for (icon_path, bytes) in ICONS {
            if *icon_path == path {
                return Ok(Some(Cow::Borrowed(bytes)));
            }
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(icon_path, _)| path.is_empty() || icon_path.starts_with(path))
            .map(|(icon_path, _)| (*icon_path).into())
            .collect())
    }
}
