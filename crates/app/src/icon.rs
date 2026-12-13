// SPDX-License-Identifier: LGPL-3.0-or-later
//! Window icon (`_NET_WM_ICON`). Window managers read it for the title bar, task list and
//! icon (Window Maker uses it for the app icon).

use cef::*;
use rustcord_core::icon;

pub fn window_icon() -> Option<Image> {
    let image = image_create()?;
    // 1x and 2x representations; CEF picks the one matching the display scale.
    let ok1 = icon::png(64).map_or(0, |p| image.add_png(1.0, Some(p)));
    let ok2 = icon::png(128).map_or(0, |p| image.add_png(2.0, Some(p)));
    (ok1 == 1 || ok2 == 1).then_some(image)
}
