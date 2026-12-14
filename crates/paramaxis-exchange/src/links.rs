//! Finding and reading the files that a project links to.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use paramaxis_core::{Document, ImportedDrawing, Keynote, Linked};

/// Where a linked file is: where it was, or else beside the project, as when
/// both have been moved together.
fn find(path: &str, project: Option<&Path>) -> Option<PathBuf> {
    let given = PathBuf::from(path);
    let folder = project.and_then(Path::parent);
    let beside = given.file_name().zip(folder).map(|(n, f)| f.join(n));
    let relative = folder.map(|f| f.join(&given));
    let places = [Some(given), relative, beside];
    places.into_iter().flatten().find(|p| p.is_file())
}

/// The words in a file from any of the programs that make plain ones.
pub(crate) fn words(bytes: &[u8]) -> String {
    let wide = |pair: fn([u8; 2]) -> u16| {
        let units = bytes[2..].as_chunks().0.iter().map(|c| pair(*c));
        String::from_utf16_lossy(&units.collect::<Vec<_>>())
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.trim_start_matches('\u{feff}').into(),
            // As older Windows programs have it, near enough.
            Err(_) => bytes
                .iter()
                .map(|b| match b {
                    0x80 => '€',
                    0x91 => '‘',
                    0x92 => '’',
                    0x93 => '“',
                    0x94 => '”',
                    0x96 => '–',
                    0x97 => '—',
                    0x80..0xa0 => ' ',
                    b => char::from(*b),
                })
                .collect(),
        },
    }
}

/// Reads a keynote file, which is looked for beside the project too.
pub fn read_keynote_file(path: &str, project: Option<&Path>) -> Result<Vec<Keynote>, String> {
    let found = find(path, project).ok_or("it is not there any more")?;
    let bytes = std::fs::read(found).map_err(|e| e.to_string())?;
    paramaxis_core::read_keynotes(&words(&bytes))
}

/// The scans that a project links to, and where each is now. They take too long
/// to read along with the rest.
pub fn find_clouds(doc: &Document, project: Option<&Path>) -> Vec<(String, Option<PathBuf>)> {
    let links = doc.links().into_iter().map(|(_, path)| path.to_string());
    let clouds: BTreeSet<String> = links.filter(|p| paramaxis_core::is_cloud(p)).collect();
    let found = clouds.into_iter().map(|path| {
        let file = find(&path, project);
        (path, file)
    });
    found.collect()
}

/// Reads every linked file again, apart from scans. Gives what is wrong with any that cannot be.
pub fn read_links(doc: &mut Document, project: Option<&Path>) -> Vec<String> {
    let links = doc.links().into_iter();
    let links = links.filter(|(_, path)| !paramaxis_core::is_cloud(path));
    let paths: BTreeSet<String> = links.map(|(_, path)| path.to_string()).collect();
    let mut problems = vec![];
    for path in paths {
        let extension = Path::new(&path).extension();
        let is_ifc = extension.is_some_and(|e| e.eq_ignore_ascii_case("ifc"));
        let linked = match find(&path, project) {
            None => Err("it is not there any more".to_string()),
            Some(found) => std::fs::read(found)
                .map_err(|e| e.to_string())
                // Some programs write accents as they please.
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .and_then(|text| match is_ifc {
                    true => crate::read_ifc(&text).map(|i| i.doc),
                    false => Document::from_file(&text).map_err(|e| e.to_string()),
                })
                .map(|doc| Linked::new(&doc)),
        };
        if let Err(problem) = &linked {
            problems.push(format!("{path}: {problem}"));
        }
        doc.set_linked(&path, linked.ok());
    }
    problems.extend(read_drawings(doc, project));
    problems
}

/// The same for linked drawings, which show as they last were until they can be
/// read again.
fn read_drawings(doc: &mut Document, project: Option<&Path>) -> Vec<String> {
    let links = doc.drawings().into_iter();
    let links = links.filter_map(|(id, path)| Some((id, path?.to_string())));
    let mut read: BTreeMap<String, Option<ImportedDrawing>> = BTreeMap::new();
    let (mut problems, mut changed) = (vec![], vec![]);
    for (id, path) in links {
        let found = read.entry(path.clone()).or_insert_with(|| {
            let drawing = match find(&path, project) {
                None => Err("it is not there any more".to_string()),
                Some(found) => std::fs::read(&found)
                    .map_err(|e| e.to_string())
                    .and_then(|b| {
                        let name = found.file_stem().unwrap_or_default().to_string_lossy();
                        crate::read_cad(b, &name).map(|read| read.drawing)
                    }),
            };
            match drawing {
                Ok(drawing) => Some(drawing),
                Err(problem) => {
                    problems.push(format!("{path}: {problem}"));
                    None
                }
            }
        });
        let old = doc.placed_drawing(id).ok().map(|p| p.drawing);
        if let Some(new) = found
            && old.is_some_and(|old| *old != *new)
        {
            changed.push((id, new.clone()));
        }
    }
    if !changed.is_empty() {
        let mut changed = changed.into_iter();
        let done = doc.transact("Reload Drawings", |t| {
            changed.try_for_each(|(id, drawing)| t.refresh_drawing(id, drawing))
        });
        problems.extend(done.err().map(|e| e.to_string()));
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_however_they_are_written() {
        let says = "F10\tBrick – 65 mm é";
        let wide: Vec<u8> = says.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(words(&[&[0xff, 0xfe], &wide[..]].concat()), says);
        assert_eq!(words(says.as_bytes()), says);
        assert_eq!(words(b"F10\tBrick \x96 65 mm \xe9"), says);
    }
}
