//! Merging per-game overrides over the defaults, and validation of both.

use serde::{Deserialize, Deserializer};

use super::host::HostParams;
use super::settings::{ButtonKind, GameOverrides, Settings};
use crate::error::DiscordError;
use crate::Result;

/// Longest template (line 1, line 2, image texts, fallback text), in characters.
pub const MAX_TEMPLATE: usize = 512;
/// Most buttons Discord shows.
pub const MAX_BUTTONS: usize = 2;
/// Longest custom button label, in characters.
pub const MAX_BUTTON_LABEL: usize = 32;
/// Longest URL, in bytes.
pub const MAX_URL: usize = 512;
/// Most privacy rules.
pub const MAX_RULES: usize = 64;

/// A present field (`null` included) is `Some`; serde's `default` makes an absent one `None`.
pub(crate) fn nullable<'de, D, T>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Whether a URL may be sent to Discord: `https://` and at most [`MAX_URL`] bytes.
pub fn is_sendable_url(url: &str) -> bool {
    super::activity::button_url(url).is_some_and(|clean| clean == url)
}

macro_rules! merge {
    ($defaults:ident, $over:ident; $($field:ident),* $(,)?) => {
        Settings {
            $($field: Clone::clone($over.$field.as_ref().unwrap_or(&$defaults.$field)),)*
            hide_after_idle_minutes: $over
                .hide_after_idle_minutes
                .unwrap_or($defaults.hide_after_idle_minutes),
            achievement_flash_seconds: $over
                .achievement_flash_seconds
                .unwrap_or($defaults.achievement_flash_seconds),
            browsing_library: $defaults.browsing_library,
        }
    };
}

/// The settings in effect for one game: each override, else the default.
pub fn effective(defaults: &Settings, overrides: Option<&GameOverrides>) -> Settings {
    let Some(over) = overrides else {
        return defaults.clone();
    };
    merge!(defaults, over;
        enabled, privacy, rules, hide_nsfw, hide_when_unfocused, status_text_source, line1,
        line2, steam_fields, unresolved_token, fallback_text, show_party, timer, large_image,
        small_image, large_image_text, small_image_text, clickable_title, clickable_line2,
        clickable_art, buttons, name,
    )
}

fn invalid(message: impl Into<String>) -> DiscordError {
    DiscordError::invalid_setting(message)
}

fn check_template(name: &str, text: &str) -> Result<()> {
    if text.chars().count() > MAX_TEMPLATE {
        return Err(invalid(format!(
            "{name} is longer than {MAX_TEMPLATE} characters"
        )));
    }
    Ok(())
}

fn check_buttons(buttons: &[ButtonKind]) -> Result<()> {
    if buttons.len() > MAX_BUTTONS {
        return Err(invalid(format!("at most {MAX_BUTTONS} buttons")));
    }
    for button in buttons {
        if let ButtonKind::Custom { label, url } = button {
            let chars = label.trim().chars().count();
            if chars == 0 || label.chars().count() > MAX_BUTTON_LABEL {
                return Err(invalid(format!(
                    "a custom button label must be 1 to {MAX_BUTTON_LABEL} characters"
                )));
            }
            if !is_sendable_url(url) {
                return Err(invalid(format!(
                    "a custom button URL must be https and at most {MAX_URL} bytes"
                )));
            }
        }
    }
    Ok(())
}

impl Settings {
    /// Checks limits; the first problem is a `discord.invalid-setting` error.
    pub fn validate(&self) -> Result<()> {
        check_template("line1", &self.line1)?;
        check_template("line2", &self.line2)?;
        check_template("largeImageText", &self.large_image_text)?;
        check_template("smallImageText", &self.small_image_text)?;
        check_template("fallbackText", &self.fallback_text)?;
        check_buttons(&self.buttons)?;
        if self.hide_after_idle_minutes == Some(0) {
            return Err(invalid("hideAfterIdleMinutes must be at least 1"));
        }
        if self.rules.len() > MAX_RULES {
            return Err(invalid(format!("at most {MAX_RULES} rules")));
        }
        Ok(())
    }
}

impl GameOverrides {
    /// Checks every set field and the application id; see [`Settings::validate`].
    pub fn validate(&self) -> Result<()> {
        if let Some(id) = &self.application_id {
            if !HostParams::is_application_id(id) {
                return Err(invalid("applicationId must be 17 to 20 digits"));
            }
        }
        effective(&Settings::default(), Some(self)).validate()
    }

    /// "Reset to default" for every field.
    pub fn reset(&mut self) {
        *self = GameOverrides::default();
    }
}
