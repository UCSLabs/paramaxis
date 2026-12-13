//! What is remembered from one time to the next, apart from any project.

use std::path::PathBuf;

use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    pub dark: bool,
    /// Only the names of the ribbon's tabs show, until one is pressed.
    pub folded: bool,
    /// Names of tabs that are not wanted.
    pub hidden: Vec<String>,
    /// Buttons added to the bar along the top: the tab each is on, and its name.
    pub quick: Vec<(String, String)>,
}

impl Settings {
    fn read(text: &str) -> Self {
        // Anything that makes no sense is as if it had never been set.
        let said: Value = serde_json::from_str(text).unwrap_or_default();
        let list = |name: &str| said[name].as_array().cloned().unwrap_or_default();
        let hidden = list("hidden tabs").into_iter();
        let quick = list("quick buttons").into_iter();
        Self {
            dark: said["dark"].as_bool().unwrap_or_default(),
            folded: said["folded ribbon"].as_bool().unwrap_or_default(),
            hidden: hidden.filter_map(|v| Some(v.as_str()?.into())).collect(),
            quick: quick
                .filter_map(|v| Some((v[0].as_str()?.into(), v[1].as_str()?.into())))
                .collect(),
        }
    }

    fn write(&self) -> String {
        json!({
            "dark": self.dark,
            "folded ribbon": self.folded,
            "hidden tabs": self.hidden,
            "quick buttons": self.quick,
        })
        .to_string()
    }

    fn file() -> Option<PathBuf> {
        Some(paramaxis_mcp::live::folder()?.join("settings.json"))
    }

    pub fn load() -> Self {
        let text = Self::file().and_then(|f| std::fs::read_to_string(f).ok());
        Self::read(&text.unwrap_or_default())
    }

    /// Losing these is no great harm, so nobody is told if it cannot be done.
    pub fn save(&self) {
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
        let all = Settings {
            dark: true,
            folded: true,
            hidden: vec!["Systems".into()],
            quick: vec![("View".into(), "History".into())],
        };
        assert_eq!(Settings::read(&all.write()), all);
        // As written before there was anything else to remember.
        assert!(Settings::read("{\"dark\": true}").dark);
        for text in [
            "",
            "nonsense",
            "[]",
            "{\"dark\": 7}",
            "{\"quick buttons\": [3, [\"a\"]]}",
        ] {
            assert_eq!(Settings::read(text), Settings::default());
        }
    }
}
