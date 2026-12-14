//! Files of shared parameters: definitions that many projects use, so that a
//! fire rating is the same thing in all of them. They are text, with tabs
//! between what each line has.

use paramaxis_core::{DataType, SharedGuid};

use crate::links::words;

/// One parameter in such a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Definition {
    pub guid: SharedGuid,
    pub name: String,
    /// What it holds, if Paramaxis has the like.
    pub kind: Option<DataType>,
    /// The same as the file calls it.
    pub holds: String,
    /// The heading that it is under in the file.
    pub group: String,
    pub about: String,
}

const KINDS: [(DataType, &str); 11] = [
    (DataType::Text, "TEXT"),
    (DataType::Text, "MULTILINETEXT"),
    (DataType::Number, "NUMBER"),
    (DataType::Integer, "INTEGER"),
    (DataType::YesNo, "YESNO"),
    (DataType::Length, "LENGTH"),
    (DataType::Area, "AREA"),
    (DataType::Volume, "VOLUME"),
    (DataType::Angle, "ANGLE"),
    (DataType::Currency, "CURRENCY"),
    (DataType::Url, "URL"),
];

/// The order that a parameter's line is in, unless the file says otherwise.
const COLUMNS: [&str; 9] = [
    "GUID",
    "NAME",
    "DATATYPE",
    "DATACATEGORY",
    "GROUP",
    "VISIBLE",
    "DESCRIPTION",
    "USERMODIFIABLE",
    "HIDEWHENNOVALUE",
];

/// A file with nothing defined in it yet.
const EMPTY: &str = "# Shared parameters, for use in many projects.\r\n\
*META\tVERSION\tMINVERSION\r\n\
META\t2\t1\r\n\
*GROUP\tID\tNAME\r\n\
*PARAM\tGUID\tNAME\tDATATYPE\tDATACATEGORY\tGROUP\tVISIBLE\tDESCRIPTION\tUSERMODIFIABLE\tHIDEWHENNOVALUE\r\n";

/// What a file says, with its groups by number and the order of its columns.
struct Contents {
    groups: Vec<(String, String)>,
    columns: Vec<String>,
    all: Vec<Definition>,
}

fn contents(text: &str) -> Result<Contents, String> {
    let mut groups: Vec<(String, String)> = vec![];
    let mut columns: Vec<String> = COLUMNS.map(String::from).to_vec();
    let mut rows = vec![];
    let mut is_one = false;
    for line in text.lines() {
        let mut cells = line.split('\t').map(str::trim);
        match cells.next().unwrap_or_default() {
            "*PARAM" => {
                columns = cells.map(str::to_uppercase).collect();
                is_one = true;
            }
            "*GROUP" | "*META" => is_one = true,
            "GROUP" => {
                if let (Some(id), Some(name)) = (cells.next(), cells.next()) {
                    groups.push((id.into(), name.into()));
                }
            }
            "PARAM" => rows.push((columns.clone(), cells.collect::<Vec<_>>())),
            _ => {}
        }
    }
    if !is_one {
        return Err("it is not a file of shared parameters".into());
    }
    let mut all: Vec<Definition> = vec![];
    for (columns, cells) in rows {
        let cell = |name: &str| {
            let at = columns.iter().position(|c| c == name)?;
            cells.get(at).copied()
        };
        let name = cell("NAME").unwrap_or_default();
        let Some(guid) = cell("GUID").and_then(SharedGuid::read) else {
            return Err(format!("{name:?} in it has no proper GUID"));
        };
        if name.is_empty() || all.iter().any(|d| d.guid == guid) {
            continue;
        }
        let holds = cell("DATATYPE").unwrap_or_default();
        let kind = KINDS.iter().find(|(_, k)| k.eq_ignore_ascii_case(holds));
        let group = cell("GROUP").unwrap_or_default();
        let group = groups.iter().find(|(id, _)| id == group);
        all.push(Definition {
            guid,
            name: name.into(),
            kind: kind.map(|(k, _)| *k),
            holds: holds.into(),
            group: group.map_or(String::new(), |(_, name)| name.clone()),
            about: cell("DESCRIPTION").unwrap_or_default().into(),
        });
    }
    Ok(Contents {
        groups,
        columns,
        all,
    })
}

/// Every parameter that a file defines, in its order.
pub fn read_definitions(bytes: &[u8]) -> Result<Vec<Definition>, String> {
    Ok(contents(&words(bytes))?.all)
}

/// A new file, with nothing in it.
pub fn no_definitions() -> Vec<u8> {
    wide(EMPTY)
}

/// Programs that read these expect them to be like this.
fn wide(text: &str) -> Vec<u8> {
    let units = std::iter::once(0xfeff).chain(text.encode_utf16());
    units.flat_map(u16::to_le_bytes).collect()
}

/// A file with one more parameter in it, under a heading that is added if it
/// is not there. Everything else stays as it was.
pub fn with_definition(bytes: &[u8], new: &Definition) -> Result<Vec<u8>, String> {
    let text = words(bytes);
    let there = contents(&text)?;
    if there.all.iter().any(|d| d.guid == new.guid) {
        return Ok(bytes.to_vec());
    }
    if there.all.iter().any(|d| d.name == new.name) {
        return Err(format!(
            "it has another parameter called {:?} already",
            new.name
        ));
    }
    let kind = KINDS.iter().find(|(k, _)| Some(*k) == new.kind);
    let (_, holds) = kind.ok_or("such a file has no name for what it holds")?;
    let clean = |text: &str| text.replace(['\t', '\r', '\n'], " ");
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let known = there.groups.iter().find(|(_, name)| *name == new.group);
    let group = match known {
        Some((id, _)) => id.clone(),
        None => {
            let ids = there.groups.iter().filter_map(|(id, _)| id.parse().ok());
            let id = ids.max().unwrap_or(0_u32).saturating_add(1);
            let is_group = |l: &String| l.starts_with("GROUP\t") || l.starts_with("*GROUP\t");
            let line = format!("GROUP\t{id}\t{}", clean(&new.group));
            match lines.iter().rposition(is_group) {
                Some(last) => lines.insert(last + 1, line),
                None => lines.extend(["*GROUP\tID\tNAME".into(), line]),
            }
            id.to_string()
        }
    };
    let cells = there.columns.iter().map(|column| match column.as_str() {
        "GUID" => new.guid.to_string(),
        "NAME" => clean(&new.name),
        "DATATYPE" => (*holds).into(),
        "GROUP" => group.clone(),
        "VISIBLE" | "USERMODIFIABLE" => "1".into(),
        "DESCRIPTION" => clean(&new.about),
        "HIDEWHENNOVALUE" => "0".into(),
        _ => String::new(),
    });
    let line = format!("PARAM\t{}", cells.collect::<Vec<_>>().join("\t"));
    let is_one = |l: &String| l.starts_with("PARAM\t") || l.starts_with("*PARAM\t");
    match lines.iter().rposition(is_one) {
        Some(last) => lines.insert(last + 1, line),
        None => lines.extend([format!("*PARAM\t{}", there.columns.join("\t")), line]),
    }
    let text = lines.join("\r\n") + "\r\n";
    let is_plain = !matches!(bytes, [0xff, 0xfe, ..] | [0xfe, 0xff, ..]);
    Ok(match is_plain && std::str::from_utf8(bytes).is_ok() {
        true => text.into_bytes(),
        false => wide(&text),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rating() -> Definition {
        Definition {
            guid: SharedGuid(7),
            name: "Fire Rating".into(),
            kind: Some(DataType::Text),
            holds: "TEXT".into(),
            group: "Doors".into(),
            about: "In minutes".into(),
        }
    }

    #[test]
    fn definitions_come_back_from_a_file_as_they_were() {
        let file = with_definition(&no_definitions(), &rating()).unwrap();
        assert_eq!(read_definitions(&file).unwrap(), [rating()]);
        let width = Definition {
            guid: SharedGuid(8),
            name: "Clear Width".into(),
            kind: Some(DataType::Length),
            holds: "LENGTH".into(),
            ..rating()
        };
        let both = with_definition(&file, &width).unwrap();
        assert_eq!(read_definitions(&both).unwrap(), [rating(), width.clone()]);
        // Under the one heading, and neither is added twice.
        assert_eq!(words(&both).matches("\r\nGROUP\t").count(), 1);
        assert_eq!(with_definition(&both, &width).unwrap(), both);
        let other = Definition {
            guid: SharedGuid(9),
            ..rating()
        };
        assert!(with_definition(&both, &other).is_err());
    }

    #[test]
    fn what_is_not_known_in_a_file_stays_there() {
        // Columns in another order, fewer of them, and a kind of our own.
        let file = "# Ours\n*META\tVERSION\tMINVERSION\nMETA\t2\t1\n*GROUP\tID\tNAME\n\
            GROUP\t4\tSteel\n*PARAM\tNAME\tGUID\tGROUP\tDATATYPE\tOWNER\n\
            PARAM\tPull\t{0000000A-0000-0000-0000-000000000001}\t4\tFORCE\tSue\n";
        let [pull] = &read_definitions(file.as_bytes()).unwrap()[..] else {
            panic!();
        };
        assert_eq!((pull.kind, pull.holds.as_str()), (None, "FORCE"));
        assert_eq!(pull.group, "Steel");
        let more = with_definition(file.as_bytes(), &rating()).unwrap();
        let text = String::from_utf8(more).unwrap();
        for line in file.lines() {
            assert!(text.contains(line), "{line}");
        }
        assert!(text.contains("GROUP\t5\tDoors"));
        assert!(
            text.contains(
                "PARAM\tFire Rating\t00000000-0000-0000-0000-000000000007\t5\tTEXT\t\r\n"
            )
        );
        assert!(read_definitions(b"Doors and windows").is_err());
        assert!(read_definitions(b"*PARAM\tGUID\tNAME\nPARAM\tx\tBad").is_err());
    }
}
