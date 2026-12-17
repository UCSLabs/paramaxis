//! What is remembered from one time to the next, apart from any project.

use std::path::PathBuf;

use crate::spelling::{Language, Rules};
use paramaxis_tools::Measures;
use serde_json::{Value, json};

/// What can be selected by clicking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selecting {
    /// Linked models, drawings and scans.
    pub links: bool,
    pub pinned: bool,
    /// Other levels shown under a plan.
    pub underlay: bool,
    /// Floors and the like by clicking anywhere in them, rather than an edge.
    pub faces: bool,
    /// Whether dragging moves things that were not selected before.
    pub drags: bool,
}

impl Default for Selecting {
    fn default() -> Self {
        Self {
            links: true,
            pinned: true,
            underlay: false,
            faces: false,
            drags: false,
        }
    }
}

impl Selecting {
    pub const ALL: [Switch; 5] = [
        Switch::Links,
        Switch::Underlay,
        Switch::Pinned,
        Switch::Faces,
        Switch::Drags,
    ];

    pub fn of(&mut self, switch: Switch) -> &mut bool {
        match switch {
            Switch::Links => &mut self.links,
            Switch::Pinned => &mut self.pinned,
            Switch::Underlay => &mut self.underlay,
            Switch::Faces => &mut self.faces,
            Switch::Drags => &mut self.drags,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Links,
    Pinned,
    Underlay,
    Faces,
    Drags,
}

impl Switch {
    pub fn name(self) -> &'static str {
        match self {
            Self::Links => "Select links",
            Self::Underlay => "Select underlay elements",
            Self::Pinned => "Select pinned elements",
            Self::Faces => "Select elements by face",
            Self::Drags => "Drag elements on selection",
        }
    }

    /// What it is called in the file of settings.
    fn key(self) -> &'static str {
        match self {
            Self::Links => "links",
            Self::Underlay => "underlay",
            Self::Pinned => "pinned",
            Self::Faces => "faces",
            Self::Drags => "drags",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    pub dark: bool,
    /// Only the names of the ribbon's tabs show, until one is pressed.
    pub folded: bool,
    /// Names of tabs that are not wanted.
    pub hidden: Vec<String>,
    /// Buttons added to the bar along the top: the tab each is on, and its name.
    pub quick: Vec<(String, String)>,
    /// Panels of the ribbon that are not wanted: the tab each is on, and its name.
    pub hidden_panels: Vec<(String, String)>,
    pub selecting: Selecting,
    /// What distances beside what is selected go to.
    pub measures: Measures,
    pub spelling: Rules,
    /// The file of parameters that many projects use.
    pub shared: Option<PathBuf>,
    /// The version that last ran, to say when it is a new one.
    pub version: Option<String>,
    /// Keyboard shortcuts that are not as usual.
    pub shortcuts: crate::shortcuts::Chosen,
}

impl Settings {
    fn read(text: &str) -> Self {
        // Anything that makes no sense is as if it had never been set.
        let said: Value = serde_json::from_str(text).unwrap_or_default();
        let list = |name: &str| said[name].as_array().cloned().unwrap_or_default();
        let hidden = list("hidden tabs").into_iter();
        let quick = list("quick buttons").into_iter();
        let pairs = |all: Vec<Value>| {
            let pair = |v: Value| Some((v[0].as_str()?.into(), v[1].as_str()?.into()));
            all.into_iter().filter_map(pair).collect()
        };
        let mut selecting = Selecting::default();
        for switch in Selecting::ALL {
            if let Some(on) = said["selecting"][switch.key()].as_bool() {
                *selecting.of(switch) = on;
            }
        }
        let measures = Measures {
            wall_centres: said["wall centres"].as_bool().unwrap_or_default(),
            opening_centres: said["opening centres"].as_bool().unwrap_or_default(),
        };
        let usual = Rules::default();
        let rule = |name: &str, usual: bool| said["spelling"][name].as_bool().unwrap_or(usual);
        let words = said["spelling"]["words"].as_array().cloned();
        let words = words.unwrap_or_default().into_iter();
        let spelling = Rules {
            language: match rule("american", false) {
                true => Language::American,
                false => Language::British,
            },
            skip_capitals: rule("skip capitals", usual.skip_capitals),
            skip_numbers: rule("skip numbers", usual.skip_numbers),
            find_repeated: rule("find repeated", usual.find_repeated),
            words: words.filter_map(|v| Some(v.as_str()?.into())).collect(),
        };
        let shortcuts = said["shortcuts"].as_object().cloned().unwrap_or_default();
        let shortcuts = shortcuts.into_iter().filter_map(|(usual, keys)| {
            let keys = keys
                .as_array()?
                .iter()
                .map(|k| Some(k.as_str()?.to_string()));
            Some((usual, keys.collect::<Option<Vec<_>>>()?))
        });
        Self {
            shortcuts: shortcuts.collect(),
            selecting,
            measures,
            spelling,
            shared: said["shared parameters"].as_str().map(PathBuf::from),
            version: said["version"].as_str().map(String::from),
            dark: said["dark"].as_bool().unwrap_or_default(),
            folded: said["folded ribbon"].as_bool().unwrap_or_default(),
            hidden: hidden.filter_map(|v| Some(v.as_str()?.into())).collect(),
            quick: pairs(quick.collect()),
            hidden_panels: pairs(list("hidden panels")),
        }
    }

    fn write(&self) -> String {
        let mut selecting = self.selecting;
        let selecting = Selecting::ALL.map(|s| (s.key().to_string(), json!(*selecting.of(s))));
        json!({
            "selecting": Value::Object(selecting.into_iter().collect()),
            "wall centres": self.measures.wall_centres,
            "opening centres": self.measures.opening_centres,
            "spelling": {
                "american": self.spelling.language == Language::American,
                "skip capitals": self.spelling.skip_capitals,
                "skip numbers": self.spelling.skip_numbers,
                "find repeated": self.spelling.find_repeated,
                "words": self.spelling.words,
            },
            "shared parameters": self.shared,
            "version": self.version,
            "dark": self.dark,
            "folded ribbon": self.folded,
            "hidden tabs": self.hidden,
            "quick buttons": self.quick,
            "hidden panels": self.hidden_panels,
            "shortcuts": self.shortcuts,
        })
        .to_string()
    }

    fn file() -> Option<PathBuf> {
        Some(paramaxis_mcp::live::folder()?.join("settings.json"))
    }

    pub fn load() -> Self {
        // Nor does the real one change how tests go.
        if cfg!(test) {
            return Self::read("");
        }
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
            hidden_panels: vec![("Architecture".into(), "Datum".into())],
            selecting: Selecting {
                pinned: false,
                drags: true,
                ..Selecting::default()
            },
            measures: Measures {
                wall_centres: true,
                opening_centres: false,
            },
            spelling: Rules {
                language: Language::American,
                skip_numbers: false,
                words: ["zedcor".to_string()].into(),
                ..Rules::default()
            },
            shared: Some("/Office/Shared.txt".into()),
            version: Some("0.1.0".into()),
            shortcuts: [("WA".into(), vec!["W2".into()]), ("DR".into(), vec![])].into(),
        };
        assert_eq!(Settings::read(&all.write()), all);
        // As written before there was anything else to remember.
        assert!(Settings::read("{\"dark\": true}").dark);
        for text in [
            "",
            "nonsense",
            "[]",
            "{\"dark\": 7}",
            "{\"selecting\": {\"links\": 3}}",
            "{\"quick buttons\": [3, [\"a\"]]}",
        ] {
            assert_eq!(Settings::read(text), Settings::default());
        }
    }
}
