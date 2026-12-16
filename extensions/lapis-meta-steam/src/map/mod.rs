//! Steam's answers as the members of a description.

pub(crate) mod achievements;
pub(crate) mod artwork;
pub(crate) mod config_paths;
pub(crate) mod config_rules;
pub(crate) mod dlc;
pub(crate) mod gallery;
pub(crate) mod metadata;
pub(crate) mod save_paths;
pub(crate) mod save_rules;
pub(crate) mod wide_anchor;

/// Whether an address can be sent: web, and without control characters.
pub(crate) fn is_web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(char::is_control)
}

/// Text without surrounding space, unless nothing is left.
pub(crate) fn given(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}
