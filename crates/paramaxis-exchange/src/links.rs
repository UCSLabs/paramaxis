//! Finding and reading the files that a project links to.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use paramaxis_core::{Document, Linked};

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

/// Reads every linked file again. Gives what is wrong with any that cannot be.
pub fn read_links(doc: &mut Document, project: Option<&Path>) -> Vec<String> {
    let links = doc.links().into_iter();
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
    problems
}
