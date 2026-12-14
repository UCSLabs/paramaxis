//! The licences of everything that the program is built with. They go with every
//! copy of it. `notices/gather.py` writes them.

use std::sync::LazyLock;

/// All of them, as they are in the file.
pub static ALL: &str = include_str!("../notices.txt");

/// Something that the program is built with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice {
    /// With its version.
    pub name: &'static str,
    pub licence: &'static str,
    /// Where it comes from.
    pub address: &'static str,
    pub text: &'static str,
}

/// Each by itself, by name.
pub static EACH: LazyLock<Vec<Notice>> = LazyLock::new(|| {
    let blocks = ALL.split("\n%%%%\n");
    let each = blocks.flat_map(|block| {
        let (names, text) = block.split_once("\n\n").unwrap_or((block, ""));
        names.lines().filter_map(move |line| {
            let mut parts = line.strip_prefix("@ ")?.split(" | ");
            Some(Notice {
                name: parts.next()?,
                licence: parts.next()?,
                address: parts.next()?,
                text: text.trim_end(),
            })
        })
    });
    let mut each: Vec<_> = each.collect();
    each.sort_by_key(|n| n.name.to_lowercase());
    each
});

#[cfg(test)]
mod tests {
    use super::*;

    /// If this fails, run `python3 notices/gather.py`.
    #[test]
    fn everything_built_with_has_its_notice() {
        let lock = include_str!("../../../Cargo.lock");
        let mut seen = 0;
        for package in lock.split("[[package]]").skip(1) {
            let of = |key: &str| {
                let found = package.lines().find_map(|l| l.strip_prefix(key));
                found.map(|v| v.trim_matches([' ', '=', '"']))
            };
            // Those without are our own.
            if of("source").is_none() {
                continue;
            }
            let name = format!("{} {}", of("name").unwrap(), of("version").unwrap());
            let notice = EACH.iter().find(|n| n.name == name);
            assert!(
                notice.is_some_and(|n| n.text.len() > 80),
                "{name} has no notice: run python3 notices/gather.py"
            );
            seen += 1;
        }
        assert!(seen > 300);
        for other in ["Fira Sans", "British spelling dictionary"] {
            assert!(EACH.iter().any(|n| n.name == other), "{other}");
        }
    }
}
