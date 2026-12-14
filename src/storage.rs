use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::modbus::{ByteOrder, Decode, Transport};
use crate::model::DataMode;
use crate::serial::config::PortSettings;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Suffix {
    pub name: String,
    /// Escape-syntax source text, e.g. `\r\n` or `\x0D\x0A`.
    pub text: String,
}

/// A saved serial command with the original encoding and suffix.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct SavedCommand {
    pub text: String,
    pub mode: DataMode,
    pub suffix: String,
}

pub const BUILTIN_COUNT: usize = 4;

pub fn builtin_suffixes() -> Vec<Suffix> {
    vec![
        Suffix { name: "无".into(), text: String::new() },
        Suffix { name: "\\r".into(), text: "\\r".into() },
        Suffix { name: "\\n".into(), text: "\\n".into() },
        Suffix { name: "\\r\\n".into(), text: "\\r\\n".into() },
    ]
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct ModbusConfig {
    pub transport: Transport,
    pub tcp_host: String,
    pub tcp_port: String,
    pub slave: String,
    pub fc: u8,
    pub start: String,
    pub qty: String,
    pub value: String,
    pub values: String,
    pub poll_interval: String,
    pub coil_on: bool,
    pub decode: Decode,
    pub byte_order: ByteOrder,
}

impl Default for ModbusConfig {
    fn default() -> Self {
        Self {
            transport: Transport::Rtu,
            tcp_host: "127.0.0.1".into(),
            tcp_port: "502".into(),
            slave: "1".into(),
            fc: 3,
            start: "0".into(),
            qty: "1".into(),
            value: "0".into(),
            values: "0".into(),
            poll_interval: "1000".into(),
            coil_on: true,
            decode: Decode::Raw,
            byte_order: ByteOrder::Abcd,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub settings: PortSettings,
    pub custom_suffixes: Vec<Suffix>,
    pub saved_commands: Vec<SavedCommand>,
    pub suffix_idx: usize,
    pub tx_mode: DataMode,
    pub rx_mode: DataMode,
    pub show_ts: bool,
    pub auto_scroll: bool,
    pub modbus: ModbusConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            settings: PortSettings::default(),
            custom_suffixes: vec![],
            saved_commands: vec![],
            suffix_idx: 3,
            tx_mode: DataMode::Ascii,
            rx_mode: DataMode::Ascii,
            show_ts: true,
            auto_scroll: true,
            modbus: ModbusConfig::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct TabsConfig {
    pub tabs: Vec<AppConfig>,
    #[serde(default)]
    pub active_tab: usize,
}

impl TabsConfig {
    fn from_json(json: &str) -> serde_json::Result<Self> {
        serde_json::from_str(json).or_else(|_| {
            let config = serde_json::from_str(json)?;
            Ok(Self {
                tabs: vec![config],
                active_tab: 0,
            })
        })
    }
}

impl Default for TabsConfig {
    fn default() -> Self {
        Self {
            tabs: vec![AppConfig::default()],
            active_tab: 0,
        }
    }
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join("serial-debug").join("config.json"))
}

pub fn load() -> TabsConfig {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| TabsConfig::from_json(&s).ok())
        .unwrap_or_default()
}

pub fn save(cfg: &TabsConfig) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(p, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_without_modbus_or_dtr_uses_defaults() {
        let json = r#"{
            "settings": {
                "port_name": "COM2",
                "baud_rate": 115200,
                "data_bits": 8,
                "stop_bits": 1,
                "parity": "None",
                "flow": "None"
            },
            "custom_suffixes": [],
            "suffix_idx": 3,
            "tx_mode": "Ascii",
            "rx_mode": "Ascii",
            "show_ts": true,
            "auto_scroll": true
        }"#;
        let workspace = TabsConfig::from_json(json).unwrap();
        assert_eq!(workspace.active_tab, 0);
        let [cfg] = workspace.tabs.as_slice() else {
            panic!("legacy settings should become one tab");
        };
        assert_eq!(cfg.settings.port_name, "COM2");
        assert_eq!(cfg.settings.baud_rate, 115200);
        assert_eq!(cfg.modbus, ModbusConfig::default());
        assert!(!cfg.settings.dtr_on_open);
        assert!(cfg.saved_commands.is_empty());
    }

    #[test]
    fn tabs_restore_their_own_settings_and_active_tab() {
        let mut first = AppConfig::default();
        first.settings.port_name = "COM2".into();
        first.settings.baud_rate = 9600;
        let mut second = AppConfig::default();
        second.settings.port_name = "COM5".into();
        second.settings.baud_rate = 115200;
        let cfg = TabsConfig {
            tabs: vec![first, second],
            active_tab: 1,
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let restored = TabsConfig::from_json(&json).unwrap();

        assert_eq!(restored.active_tab, 1);
        let ports: Vec<_> = restored
            .tabs
            .iter()
            .map(|tab| (tab.settings.port_name.as_str(), tab.settings.baud_rate))
            .collect();
        assert_eq!(ports, [("COM2", 9600), ("COM5", 115200)]);
    }

    #[test]
    fn saved_commands_keep_order_and_send_settings() {
        let cfg = AppConfig {
            saved_commands: vec![
                SavedCommand {
                    text: "AT".into(),
                    mode: DataMode::Ascii,
                    suffix: "\\r\\n".into(),
                },
                SavedCommand {
                    text: "AA 55".into(),
                    mode: DataMode::Hex,
                    suffix: String::new(),
                },
            ],
            ..AppConfig::default()
        };
        let json = serde_json::to_string(&cfg).unwrap();
        let restored: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.saved_commands, cfg.saved_commands);
    }

    #[test]
    fn enabled_dtr_round_trips() {
        let mut cfg = AppConfig::default();
        cfg.settings.dtr_on_open = true;
        let json = serde_json::to_string(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(back.settings.dtr_on_open);
    }

    #[test]
    fn modbus_config_round_trip() {
        let mut cfg = AppConfig::default();
        cfg.modbus.transport = Transport::Tcp;
        cfg.modbus.tcp_host = "plc.local".into();
        cfg.modbus.tcp_port = "1502".into();
        cfg.modbus.decode = Decode::F32;
        cfg.modbus.byte_order = ByteOrder::Cdab;
        cfg.modbus.fc = 0x10;
        cfg.modbus.values = "1 2 3".into();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.modbus, cfg.modbus);
    }
}
