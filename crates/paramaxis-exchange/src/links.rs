//! Finding and reading the files that a project links to.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use paramaxis_core::{Document, ImportedDrawing, Linked};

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
