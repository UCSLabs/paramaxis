//! What is remembered from one time to the next, apart from any project.

use std::path::PathBuf;

use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Settings {
    pub dark: bool,
}

impl Settings {
    fn read(text: &str) -> Self {
        // Anything that makes no sense is as if it had never been set.
        let said: Value = serde_json::from_str(text).unwrap_or_default();
        Self {
            dark: said["dark"].as_bool().unwrap_or_default(),
        }
    }

    fn write(self) -> String {
        json!({"dark": self.dark}).to_string()
    }

    fn file() -> Option<PathBuf> {
        Some(paramaxis_mcp::live::folder()?.join("settings.json"))
    }

    pub fn load() -> Self {
        let text = Self::file().and_then(|f| std::fs::read_to_string(f).ok());
        Self::read(&text.unwrap_or_default())
    }

    /// Losing these is no great harm, so nobody is told if it cannot be done.
    pub fn save(self) {
        // Tests are not to change how the real one looks.
        if cfg!(test) {
            return;
        }
        if let Some(file) = Self::file()
            && let Some(folder) = file.parent()
            && std::fs::create_dir_all(folder).is_ok()
        {
            let _ = std::fs::write(file, self.write());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_they_were() {
        let dark = Settings { dark: true };
        assert_eq!(Settings::read(&dark.write()), dark);
        for text in ["", "nonsense", "[]", "{\"dark\": 7}"] {
            assert_eq!(Settings::read(text), Settings::default());
        }
    }
}
