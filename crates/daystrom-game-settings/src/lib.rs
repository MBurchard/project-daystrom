//! Settings contract shared by the Daystrom backend and injected game mod.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

/// Highest Standard Recruit batch size verified to be safe in the game client.
pub const STANDARD_RECRUIT_MAX: u32 = 150;
/// Highest Transporter Pattern batch size verified to be safe in the game client.
pub const TRANSPORTER_PATTERN_MAX: u32 = 150;

/// Deserialize an `Option<T>` that returns `None` for type mismatches instead of failing.
pub fn lenient_option<'de, T: Deserialize<'de>, D: Deserializer<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    Ok(T::deserialize(deserializer).ok())
}

/// Deserialize the Standard Recruit limit leniently and enforce the highest verified safe batch size.
fn standard_recruit_max<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    Ok(u32::deserialize(deserializer).ok().map(|value| value.min(STANDARD_RECRUIT_MAX)))
}

/// Deserialize the Transporter Pattern limit leniently and enforce the highest verified safe batch size.
fn transporter_pattern_max<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    Ok(u32::deserialize(deserializer)
        .ok()
        .map(|value| value.min(TRANSPORTER_PATTERN_MAX)))
}

/// UI settings that control in-game appearance.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct GameUiSettings {
    /// UI scale percentage (50-200). Applied as a multiplier on the original scale factor.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub scale: Option<u32>,
    /// System view zoom distance (1000-3000). Controls the default camera distance when entering a system.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub system_zoom: Option<u32>,
    /// Ship names visibility distance (1000-3000). Controls how far ship names stay visible.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub ship_names_visible: Option<u32>,
    /// Whether to auto-open the chat sidebar when the game starts.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_open_sidebar: Option<bool>,
    /// Whether to auto-expand the job queue panel from compact to full view.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_expand_job_queue: Option<bool>,
    /// Whether to skip the shop reveal sequence animation when opening loot boxes.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub skip_reveal_sequence: Option<bool>,
    /// Whether to skip the first interstitial and suppress automatic purchase-offer popups.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub skip_first_popup: Option<bool>,
}

/// Toast banner suppression settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct GameBannerSettings {
    /// Whether to suppress all toast banner notifications.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub disable_all: Option<bool>,
    /// List of specific banner type names to suppress (e.g. `["Victory", "Defeat"]`).
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub disabled_types: Option<Vec<String>>,
}

/// Cargo auto-open settings for the target viewer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct GameCargoViewSettings {
    /// Whether to auto-open cargo after selecting a target.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub enabled: Option<bool>,
    /// Whether hostile targets should auto-open cargo.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub show_for_hostiles: Option<bool>,
    /// Whether armada targets should auto-open cargo.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub show_for_armadas: Option<bool>,
    /// Whether player stations should auto-open cargo.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub show_for_stations: Option<bool>,
    /// Whether player ships should auto-open cargo.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub show_for_players: Option<bool>,
}

impl GameCargoViewSettings {
    /// Default cargo-view settings used by both processes.
    pub const DEFAULT: Self = Self {
        enabled: Some(false),
        show_for_hostiles: Some(true),
        show_for_armadas: Some(true),
        show_for_stations: Some(true),
        show_for_players: Some(false),
    };
}

impl Default for GameCargoViewSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Optional upper bounds for selected in-game sliders.
///
/// Missing values preserve the maximum supplied by the game. Configured values only extend that maximum; they never
/// reduce it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct GameSliderLimitSettings {
    /// Maximum number of Standard Recruit bundles selectable at once.
    #[serde(
        default,
        deserialize_with = "standard_recruit_max",
        skip_serializing_if = "Option::is_none"
    )]
    pub standard_recruit_max: Option<u32>,
    /// Maximum number of alliance-donation units selectable at once.
    #[serde(
        default,
        deserialize_with = "lenient_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub alliance_donation_max: Option<u32>,
    /// Maximum number of Transporter Pattern exchanges selectable at once.
    #[serde(
        default,
        deserialize_with = "transporter_pattern_max",
        skip_serializing_if = "Option::is_none"
    )]
    pub transporter_pattern_max: Option<u32>,
}

/// Game-related settings sent from Daystrom to the game mod.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct GameSettings {
    /// In-game UI appearance.
    #[serde(default)]
    pub ui: GameUiSettings,
    /// Toast banner suppression.
    #[serde(default)]
    pub banners: GameBannerSettings,
    /// Cargo auto-open behaviour.
    #[serde(default)]
    pub cargo_view: GameCargoViewSettings,
    /// Optional upper bounds for selected in-game sliders.
    #[serde(default)]
    pub slider_limits: GameSliderLimitSettings,
    /// Keyboard shortcut overrides. Key = action name, value = bound key (empty = disabled).
    /// Absent keys use their default binding.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shortcuts: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_sections_preserve_game_defaults() {
        let settings: GameSettings = serde_json::from_str("{}").unwrap();

        assert_eq!(
            serde_json::to_value(settings).unwrap(),
            serde_json::json!({
                "ui": {},
                "banners": {},
                "cargo_view": {
                    "enabled": false,
                    "show_for_hostiles": true,
                    "show_for_armadas": true,
                    "show_for_stations": true,
                    "show_for_players": false
                },
                "slider_limits": {}
            })
        );
    }

    #[test]
    fn malformed_optional_values_do_not_discard_other_settings() {
        let settings: GameSettings = serde_json::from_value(serde_json::json!({
            "ui": {"scale": "invalid", "system_zoom": 1500, "auto_open_sidebar": 1},
            "banners": {"disable_all": "invalid", "disabled_types": ["Victory"]},
            "cargo_view": {"enabled": true, "show_for_hostiles": "invalid"}
        }))
        .unwrap();

        assert_eq!(settings.ui.scale, None);
        assert_eq!(settings.ui.system_zoom, Some(1500));
        assert_eq!(settings.ui.auto_open_sidebar, None);
        assert_eq!(settings.banners.disable_all, None);
        assert_eq!(settings.banners.disabled_types, Some(vec!["Victory".to_owned()]));
        assert_eq!(settings.cargo_view.enabled, Some(true));
        assert_eq!(settings.cargo_view.show_for_hostiles, None);
    }

    #[test]
    fn slider_limits_preserve_supported_values_and_cap_larger_batches() {
        for (configured, expected) in [(0, 0), (50, 50), (149, 149), (150, 150), (151, 150), (u32::MAX, 150)] {
            let settings: GameSliderLimitSettings = serde_json::from_value(serde_json::json!({
                "standard_recruit_max": configured,
                "transporter_pattern_max": configured,
                "alliance_donation_max": u32::MAX
            }))
            .unwrap();

            assert_eq!(settings.standard_recruit_max, Some(expected), "configured: {configured}");
            assert_eq!(settings.transporter_pattern_max, Some(expected), "configured: {configured}");
            assert_eq!(settings.alliance_donation_max, Some(u32::MAX));
        }
    }

    #[test]
    fn invalid_slider_values_do_not_discard_valid_limits() {
        for invalid in [
            serde_json::json!(null),
            serde_json::json!("150"),
            serde_json::json!(-1),
            serde_json::json!(150.5),
            serde_json::json!(u64::from(u32::MAX) + 1),
            serde_json::json!(true),
            serde_json::json!([]),
            serde_json::json!({}),
        ] {
            let settings: GameSliderLimitSettings = serde_json::from_value(serde_json::json!({
                "standard_recruit_max": invalid,
                "transporter_pattern_max": invalid,
                "alliance_donation_max": 80
            }))
            .unwrap();

            assert_eq!(settings.standard_recruit_max, None, "invalid: {invalid}");
            assert_eq!(settings.transporter_pattern_max, None, "invalid: {invalid}");
            assert_eq!(settings.alliance_donation_max, Some(80));

            let settings: GameSliderLimitSettings = serde_json::from_value(serde_json::json!({
                "alliance_donation_max": invalid,
                "transporter_pattern_max": 120
            }))
            .unwrap();

            assert_eq!(settings.alliance_donation_max, None, "invalid: {invalid}");
            assert_eq!(settings.transporter_pattern_max, Some(120));
        }
    }

    #[test]
    fn partial_cargo_settings_preserve_explicit_choices_and_absent_fields() {
        let settings: GameSettings = serde_json::from_value(serde_json::json!({
            "cargo_view": {"enabled": true, "show_for_hostiles": false}
        }))
        .unwrap();

        assert_eq!(settings.cargo_view.enabled, Some(true));
        assert_eq!(settings.cargo_view.show_for_hostiles, Some(false));
        assert_eq!(settings.cargo_view.show_for_armadas, None);
        assert_eq!(settings.cargo_view.show_for_stations, None);
        assert_eq!(settings.cargo_view.show_for_players, None);
    }

    #[test]
    fn settings_round_trip_preserves_the_wire_contract() {
        let payload = serde_json::json!({
            "ui": {"scale": 125, "skip_reveal_sequence": false},
            "banners": {"disable_all": false, "disabled_types": ["Victory", "Defeat"]},
            "cargo_view": {"enabled": true, "show_for_players": false},
            "slider_limits": {"standard_recruit_max": 150, "transporter_pattern_max": 120},
            "shortcuts": {"trigger_main_action": "", "open_chat": "KeyC"}
        });
        let settings: GameSettings = serde_json::from_value(payload.clone()).unwrap();
        let serialized = serde_json::to_value(&settings).unwrap();

        assert_eq!(serialized, payload);
        assert_eq!(serde_json::from_value::<GameSettings>(serialized).unwrap(), settings);
    }

    #[test]
    fn unknown_fields_allow_newer_settings_to_be_read() {
        let settings: GameSettings = serde_json::from_value(serde_json::json!({
            "future_section": {"enabled": true},
            "ui": {"future_option": true, "scale": 125},
            "slider_limits": {"future_limit": 100, "transporter_pattern_max": 120}
        }))
        .unwrap();

        assert_eq!(settings.ui.scale, Some(125));
        assert_eq!(settings.slider_limits.transporter_pattern_max, Some(120));
    }
}
