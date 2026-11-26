//! Where HarmonyOS keeps the system's fonts.
//!
//! Only the platform fact lives here: the directories worth scanning. Reading a file and
//! turning it into glyphs (fontdb in a GPUI host, `FontDefinitions` in an egui one) stays
//! with the caller, so several hosts can share this module without competing over state.

use std::path::PathBuf;

/// Directories HarmonyOS installs its fonts in, most important first.
///
/// HarmonyOS keeps its own faces (HarmonyOS Sans, the CJK families) under
/// `/system/fonts`; the maker's additions sit beside them, in the same layout
/// Android uses.
pub fn system_font_dirs() -> Vec<PathBuf> {
    ["/system/fonts", "/system/fonts/app", "/product/fonts", "/system_ext/fonts"]
        .iter()
        .map(PathBuf::from)
        .collect()
}
