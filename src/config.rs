use std::{fmt::Display, fs, io, ops::Deref, sync::LazyLock};

use serde::{Deserialize, Serialize};
use serde_inline_default::serde_inline_default;
use systemd::sd_journal_log;

const VRAM_BOOST_DEFAULT: bool = true;
const RAM_BOOST_DEFAULT: bool = false;
const CPU_BOOST_DEFAULT: bool = false;
const VRAM_BOOST_VALUE_DEFAULT: f32 = 100.0;
const RAM_BOOST_VALUE_DEFAULT: f32 = 100.0;
const CPU_BOOST_VALUE_DEFAULT: i32 = 10_000;
const DEBUG_LOGS_DEFAULT: bool = cfg!(debug_assertions);

#[serde_inline_default]
#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde_inline_default(VRAM_BOOST_DEFAULT)]
    pub vram_boost: bool,
    #[serde_inline_default(CPU_BOOST_DEFAULT)]
    pub cpu_boost: bool,
    #[serde_inline_default(RAM_BOOST_DEFAULT)]
    pub ram_boost: bool,
    #[serde_inline_default(VRAM_BOOST_VALUE_DEFAULT)]
    pub vram_boost_value: f32,
    #[serde_inline_default(RAM_BOOST_VALUE_DEFAULT)]
    pub ram_boost_value: f32,
    #[serde_inline_default(CPU_BOOST_VALUE_DEFAULT)]
    pub cpu_boost_value: i32,
    #[serde_inline_default(DEBUG_LOGS_DEFAULT)]
    pub debug_logs: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            vram_boost: VRAM_BOOST_DEFAULT,
            cpu_boost: CPU_BOOST_DEFAULT,
            ram_boost: RAM_BOOST_DEFAULT,
            vram_boost_value: VRAM_BOOST_VALUE_DEFAULT,
            ram_boost_value: RAM_BOOST_VALUE_DEFAULT,
            cpu_boost_value: CPU_BOOST_VALUE_DEFAULT,
            debug_logs: DEBUG_LOGS_DEFAULT,
        }
    }
}
impl Display for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "vram_boost: {}\nvram_boost_value: {}\ncpu_boost: {}\ncpu_boost_value: {}\nram_boost: {}\nram_boost_value: {}\ndebug_logs: {}",
            self.vram_boost,
            self.vram_boost_value,
            self.cpu_boost,
            self.cpu_boost_value,
            self.ram_boost,
            self.ram_boost_value,
            self.debug_logs
        )
    }
}
impl Config {
    fn limit(mut self) -> Self {
        if !self.vram_boost_value.is_finite()
            || self.vram_boost_value < 0.0
            || 100.0 < self.vram_boost_value
        {
            sd_journal_log!(
                4,
                "vram_boost_value must be between 0.0 and 100.0 inclusive. Setting to 100.0"
            )
            .unwrap_or(());

            self.vram_boost_value = VRAM_BOOST_VALUE_DEFAULT;
        }
        if self.cpu_boost_value < 100 || 10_000 < self.cpu_boost_value {
            sd_journal_log!(
                4,
                "cpu_boost_value must be between 100 and 10000 inclusive. Setting to 10000"
            )
            .unwrap_or(());
            self.cpu_boost_value = CPU_BOOST_VALUE_DEFAULT;
        }
        if !self.ram_boost_value.is_finite()
            || self.ram_boost_value < 0.0
            || 100.0 < self.ram_boost_value
        {
            sd_journal_log!(
                4,
                "ram_boost_value must be between 0.0 and 100.0 inclusive. Setting to 100.0"
            )
            .unwrap_or(());
            self.ram_boost_value = RAM_BOOST_VALUE_DEFAULT;
        }
        self
    }
}

pub static CONFIG: LazyLock<Config> = LazyLock::new(|| {
    let path = xdg::BaseDirectories::new().find_config_file("hyprland-focused-booster.toml");
    if let Some(config_path) = path {
        let config = fs::read_to_string(config_path);
        parse_config(config)
    } else {
        sd_journal_log!(5, "Could not find config file. Using default config").unwrap_or(());
        Config::default()
    }
});

fn parse_config(config: Result<impl Deref<Target = str>, io::Error>) -> Config {
    match config {
        Ok(config) => {
            let toml = basic_toml::from_str::<Config>(&config);
            match toml {
                Ok(config) => {
                    sd_journal_log!(5, "Using config from config file").unwrap_or(());
                    config.limit()
                }
                Err(e) => {
                    sd_journal_log!(3, "Error {e} when parsing config. Using default values")
                        .unwrap_or(());
                    Config::default()
                }
            }
        }
        Err(e) => {
            sd_journal_log!(3, "Error {e} when reading config. Using default values").unwrap_or(());
            Config::default()
        }
    }
}

#[cfg(test)]
mod test {
    use std::io::{self, ErrorKind};

    use crate::config::{Config, parse_config};

    #[test]
    fn test_valid_config_parsing() {
        let valid_toml = Ok(r#"
            vram_boost = true
            cpu_boost = true
            ram_boost = true
            vram_boost_value = 100
            ram_boost_value = 100
            cpu_boost_value = 10000
            debug_logs = true
        "#);
        let assert_config = Config {
            cpu_boost: true,
            ram_boost: true,
            debug_logs: true,
            ..Config::default()
        };
        assert_eq!(parse_config(valid_toml), assert_config);
    }
    #[test]
    fn test_partial_config_parsing() {
        let partial_toml = Ok(r#"
            vram_boost = true
            vram_boost_value = 100
            cpu_boost_value = 1000
        "#);
        let assert_config = Config {
            cpu_boost_value: 1000,
            ..Config::default()
        };
        assert_eq!(parse_config(partial_toml), assert_config);
    }
    #[test]
    fn test_invalid_config_parsing() {
        let invalid_toml = Ok(r#"
            cpu_boost = 1
            vram_boost = 10
            vram_boost_value = false
        "#);
        let assert_config = Config::default();
        assert_eq!(parse_config(invalid_toml), assert_config);
    }
    #[test]
    fn test_malformed_config_parsing() {
        let malformed_toml = Ok(r#"
            [header
            vram_boost_value = false
        "#);
        let assert_config = Config::default();
        assert_eq!(parse_config(malformed_toml), assert_config);
    }
    #[test]
    fn test_empty_config_parsing() {
        let empty_toml = Ok(r#""#);
        let assert_config = Config::default();
        assert_eq!(parse_config(empty_toml), assert_config);
    }
    #[test]
    fn test_error_config_parsing() {
        let assert_config = Config::default();
        assert_eq!(
            parse_config(Err::<String, io::Error>(io::Error::new(
                ErrorKind::NotFound,
                "test error"
            ))),
            assert_config
        );
    }
    #[test]
    fn test_config_clamping_upper() {
        let valid_toml = Ok(r#"
            cpu_boost = true
            vram_boost_value = 200
            ram_boost_value = 200
            cpu_boost_value = 100000
        "#);
        assert_eq!(
            parse_config(valid_toml),
            Config {
                cpu_boost: true,
                ..Config::default()
            }
        );
    }
    #[test]
    fn test_config_clamping_lower() {
        let valid_toml = Ok(r#"
            cpu_boost = true
            vram_boost_value = -1
            ram_boost_value = -1
            cpu_boost_value = -1
        "#);
        assert_eq!(
            parse_config(valid_toml),
            Config {
                cpu_boost: true,
                ..Config::default()
            }
        );
    }
    #[test]
    fn test_config_clamping_nan() {
        let valid_toml = Ok(r#"
            cpu_boost = true
            vram_boost_value = nan
            ram_boost_value = inf
        "#);
        assert_eq!(
            parse_config(valid_toml),
            Config {
                cpu_boost: true,
                ..Config::default()
            }
        );
    }
}
