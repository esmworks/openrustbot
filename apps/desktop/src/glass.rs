//! The dark glass the app's surfaces outside its window are made of (`island`, `bot_dock`). The desktop shows through
//! it, blurred by the system and darkened enough to read white words on; where the system blurs nothing, the darkening
//! alone is drawn.

use rune::{Color, El, MacVisualEffectMaterial, MaterialParams, SystemMaterial};

/// Makes `el`, already given its corners, of glass.
pub(crate) fn glass(el: El) -> El {
    el.fill(Color { r: 0.02, g: 0.02, b: 0.03, a: 0.55 })
        .border(1.0, Color::WHITE.alpha(0.14))
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.3))
        .system_material_with(SystemMaterial::Popover, MaterialParams::new().macos_material(MacVisualEffectMaterial::HudWindow))
}

/// Makes `el`, already given its corners, of the dark the glass stands beside, with nothing showing through: for what
/// is read or written in, where whatever is behind would run into the words.
pub(crate) fn dark(el: El) -> El {
    el.fill(Color { r: 0.0103, g: 0.0103, b: 0.0116, a: 1.0 })
        .border(1.0, Color::WHITE.alpha(0.12))
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.35))
}
