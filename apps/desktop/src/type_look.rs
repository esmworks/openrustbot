//! How the windows draw text: which of the bundled fonts are the sans and the mono, and how glyphs are rasterised.

/// The sans and mono families the theme's bundled fonts carry. A family not among them is not found, and the text
/// asked for in it falls back to the sans, so code would read as prose.
pub(crate) const FAMILIES: (&str, &str) = rune_theme_opencode::FAMILIES;

/// How the windows rasterise text. Rune's macOS default grows every glyph the way CoreText's font smoothing does, which
/// on the light theme turns dark body text heavy and soft-edged; without that growth the text keeps its design weight
/// and reads crisp, as a web page with `-webkit-font-smoothing: antialiased` does. Other systems keep Rune's default.
pub(crate) fn text_rendering() -> rune::FontSmoothing {
    if cfg!(target_os = "macos") { rune::FontSmoothing::Off } else { rune::FontSmoothing::default() }
}
