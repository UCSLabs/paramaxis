//! Working on one project with other people, through a central file that all
//! can reach.

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use iced::Task;
use paramaxis_core::browse::Shelf;
use paramaxis_core::{
    BuiltIn, Document, ElementId, Load, Merge, Point2, Setting, Value, outline_round, read_survey,
};
use paramaxis_exchange::{find_clouds, read_links, timestamp, write_gbxml};
use paramaxis_view::Camera;

use crate::app::{App, Command, Message as AppMessage};
use crate::files;
use crate::review::{self, FrameMessage, Message, Page};
use crate::sheet;

/// Held while the central file is being read and written, so that no two
/// people do both at once.
struct Lock(PathBuf);

/// A lock older than this was left by a program that stopped halfway.
const ABANDONED: Duration = Duration::from_secs(120);

impl Lock {
    fn on(central: &Path) -> Result<Self, String> {
        let mut name = central.file_name().unwrap_or_default().to_owned();
        name.push(".lock");
        let path = central.with_file_name(name);
        let age = fs::metadata(&path).and_then(|m| m.modified()).ok();
        let age = age.and_then(|t| SystemTime::now().duration_since(t).ok());
        if age.is_some_and(|age| age > ABANDONED) {
            // Whoever else notices the same thing may be first.
            let _ = fs::remove_file(&path);
        }
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => Ok(Self(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                Err("someone else is synchronising; try again in a moment".into())
            }
            Err(e) => Err(format!("{}: {e}", central.display())),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// How many earlier versions of a central file are kept.
const BACKUPS: usize = 20;

fn backup_folder(central: &Path) -> PathBuf {
    let stem = central.file_stem().unwrap_or_default().to_string_lossy();
    central.with_file_name(format!("{stem} backups"))
}

/// Every backup of a central file, the latest first.
fn backups_of(central: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(backup_folder(central)).into_iter().flatten();
    let files = files.filter_map(|f| Some(f.ok()?.path()));
    let mut files: Vec<_> = files
        .filter(|p| p.extension().is_some_and(|e| e == "paramaxis"))
        .collect();
    files.sort();
    files.reverse();
    files
}

/// Keeps a copy of the central file as it is, and lets go of the oldest.
fn back_up(central: &Path) -> Result<(), String> {
    let folder = backup_folder(central);
    let wrong = |e: std::io::Error| format!("{}: {e}", folder.display());
    fs::create_dir_all(&folder).map_err(wrong)?;
    let when = timestamp(SystemTime::now()).replace(':', "-");
    // Always with a number, so that they sort by age.
    let name = |n: u32| format!("{when} {n:02}.paramaxis");
    let free = (1..).map(|n| folder.join(name(n))).find(|p| !p.exists());
    fs::copy(central, free.unwrap_or_default()).map_err(wrong)?;
    for old in backups_of(central).into_iter().skip(BACKUPS) {
        // One too many is no reason to stop.
        let _ = fs::remove_file(old);
    }
    Ok(())
}

/// The folder and name of somebody's own copy.
fn copy_of(central: &Path, user: &str) -> PathBuf {
    let safe = |c: char| match c.is_alphanumeric() || "-_. ".contains(c) {
        true => c,
        false => '-',
    };
    let user: String = user.chars().map(safe).collect();
    let stem = central.file_stem().unwrap_or_default().to_string_lossy();
    central.with_file_name(format!("{stem} - {user}.paramaxis"))
}

fn outcome(merge: &Merge) -> String {
    let count = |n: usize, what: &str| (n > 0).then(|| format!("{n} {what}"));
    let parts = [
        count(merge.sent, "sent"),
        count(merge.received, "received"),
        count(
            merge.conflicts.len(),
            "changed by both, where the central version stays",
        ),
        count(merge.refused.len(), "refused, as their workset is kept"),
        count(merge.lost.len(), "lost what they stood on"),
        count(merge.renamed.len(), "renamed, as the name was taken"),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    match parts.is_empty() {
        true => "there was nothing new".into(),
        false => parts.join(", "),
    }
}

fn save_page(name: String, page: String) -> Task<AppMessage> {
    sheet::save(name, "Web page", "html", page.into_bytes()).map(AppMessage::Exported)
}

impl App {
    pub fn update_review(&mut self, message: Message) -> Task<AppMessage> {
        self.notice = None;
        match message {
            Message::Compare(side, category, on) => {
                match on {
                    true => self.review.sides[side].insert(category),
                    false => self.review.sides[side].remove(&category),
                };
                self.review.clashes = None;
            }
            Message::Look => {
                let [a, b] = &self.review.sides;
                self.review.clashes = Some(self.model.clashes(&self.doc, a, b));
            }
            Message::Show(ids) => self.show(&ids),
            Message::Export => {
                let found = self.review.clashes.as_deref().unwrap_or_default();
                let (name, when) = (self.files.name(), timestamp(SystemTime::now()));
                let page = review::report(&self.doc, &name, &when, found);
                return save_page(format!("{name} clashes"), page);
            }
            Message::ExportFlows => {
                let (name, when) = (self.files.name(), timestamp(SystemTime::now()));
                let page = review::flow_report(&self.doc, &name, &when, &self.review.flows);
                return save_page(format!("{name} flow and pressure"), page);
            }
            Message::ExportPanels => {
                let (name, when) = (self.files.name(), timestamp(SystemTime::now()));
                let page = review::panel_report(&self.doc, &name, &when);
                return save_page(format!("{name} panel schedules"), page);
            }
            Message::Climate(i, typed) => {
                self.review.climate[i] = typed;
                // They no longer say what the list is of.
                self.review.loads.clear();
            }
            Message::Link => {
                let dialog = rfd::AsyncFileDialog::new()
                    .add_filter(
                        "Projects, models, drawings and scans",
                        &[
                            "paramaxis",
                            "ifc",
                            "dwg",
                            "dxf",
                            "e57",
                            "las",
                            "laz",
                            "ply",
                            "xyz",
                            "pts",
                            "txt",
                            "csv",
                        ],
                    )
                    .pick_file();
                return Task::perform(dialog, |file| {
                    let path = file.map(|f| f.path().to_path_buf());
                    AppMessage::Review(Message::Linked(path))
                });
            }
            Message::Linked(None) => {}
            Message::Linked(Some(path)) => self.link(&path),
            Message::ReloadLinks => {
                let problems = self.reload_links();
                self.notice = Some(match problems.is_empty() {
                    true => "Links are up to date.".into(),
                    false => format!("Not loaded: {}", problems.join("; ")),
                });
            }
            Message::Help => {}
            Message::OpenLinks => self.open_review(Page::Links),
            Message::DrawingLayers(id) => {
                self.review.drawing = Some(id);
                self.review.page = Some(Page::DrawingLayers);
            }
            Message::ShowLayer(id, layer, on) => {
                self.change("Layers of Drawing", |t| t.set_layer_shown(id, &layer, on));
            }
            Message::CopyDatums(link) => {
                let mut count = 0;
                self.change("Copy and Monitor", |t| {
                    count = t.copy_and_monitor(link)?;
                    Ok(())
                });
                if self.notice.is_none() {
                    self.notice = Some(format!("Watching {count} more levels and grids."));
                }
            }
            Message::PlaceBySurvey(id) => {
                self.change("Place by Survey", |t| t.place_by_survey(id));
                if self.notice.is_none() {
                    self.notice = Some("It is where its own coordinates say.".into());
                }
            }
            Message::TakeSurvey(id) => {
                self.change("Take Coordinates", |t| t.take_survey(id));
                if self.notice.is_none() {
                    let why = "This project now has the coordinates and true north of the link.";
                    self.notice = Some(why.into());
                }
            }
            Message::Unlink(id) => self.change("Remove Link", |t| t.delete(id)),
            Message::Unwatch(id) => self.change("Stop Monitoring", |t| t.delete(id)),
            Message::Accept(id) => self.change("Accept Change", |t| t.accept_drift(id)),
            Message::AcceptAll => self.change("Accept Changes", |t| {
                let drifts = t.drifts();
                drifts.iter().try_for_each(|d| t.accept_drift(d.monitor))
            }),
            Message::Browsing(message) => self.update_browsing(message),
            Message::Revisions(message) => self.update_revisions(message),
            Message::WorkPlane(message) => self.update_work_plane(message),
            Message::Coordinates(message) => self.update_coordinates(message),
            Message::Sun(message) => self.update_sun(message),
            Message::Materials(message) => self.update_materials(message),
            Message::ColorSchemes(message) => self.update_color_schemes(message),
            Message::Patterns(message) => return self.update_patterns(message),
            Message::Detail(message) => self.update_detail_levels(message),
            Message::Bring(message) => return self.update_bring(message),
            Message::Standards(message) => return self.update_standards(message),
            Message::Underlay(message) => self.update_underlay(message),
            Message::Measuring(message) => self.update_measuring(message),
            Message::Cad(message) => self.update_cad_setups(message),
            Message::Tags(message) => self.update_tag_all(message),
            Message::Parameters(message) => return self.update_project_parameters(message),
            Message::Globals(message) => self.update_global_parameters(message),
            Message::Ifc(message) => return self.update_ifc(message),
            Message::Styles(message) => self.update_object_styles(message),
            Message::LinePatterns(message) => self.update_line_patterns(message),
            Message::LineWeights(message) => self.update_line_weights(message),
            Message::ElementGraphics(message) => self.update_element_graphics(message),
            Message::Purge(message) => self.update_purge(message),
            Message::Shortcuts(message) => return self.update_shortcuts(message),
            Message::ModelText(message) => self.update_model_text(message),
            Message::Note(message) => self.update_note(message),
            Message::Referring(message) => self.update_referring(message),
            Message::Keynotes(message) => return self.update_keynotes(message),
            Message::Print(message) => return self.update_print(message),
            Message::BoxSize(message) => self.update_box_size(message),
            Message::Paste(message) => self.update_pasting(message),
            Message::Templates(message) => self.update_templates(message),
            Message::Choose(view) => self.review.shown = view,
            Message::ShowCategory(category, on) => {
                let view = self.review.shown;
                let mut hidden = self.doc.hidden_on(view);
                match on {
                    true => hidden.remove(&category),
                    false => hidden.insert(category),
                };
                let template = self.doc.upright(view).template;
                let says = |t: &ElementId| self.doc.governs(Some(*t), Setting::Visibility);
                match template.filter(says) {
                    Some(template) => self.edit_template(template, |s| s.hidden = hidden),
                    None => self.change("Visibility", |t| t.set_hidden_on(view, hidden)),
                }
            }
            Message::SameEverywhere => {
                let hidden = self.doc.hidden_on(self.review.shown);
                // Those that follow a template go on doing so.
                let mut views = review::uprights(&self.doc);
                views.retain(|v| {
                    let template = self.doc.upright(v.0).template;
                    !self.doc.governs(template, Setting::Visibility)
                });
                self.change("Visibility", |t| {
                    let mut views = views.iter();
                    views.try_for_each(|v| t.set_hidden_on(v.0, hidden.clone()))
                });
            }
            Message::WorkOutLoads => self.work_out_loads(),
            Message::Energy(i, typed) => {
                if let Some(field) = self.review.energy.get_mut(i) {
                    *field = typed;
                }
            }
            Message::CreateEnergy => match self.review.energy_settings(self.doc.energy()) {
                Ok(settings) => {
                    let created = paramaxis_core::EnergySettings {
                        created: true,
                        ..settings
                    };
                    let name = match self.doc.energy().created {
                        true => "Energy Settings",
                        false => "Create Energy Model",
                    };
                    if created != self.doc.energy() {
                        self.change(name, |t| t.set_energy(created));
                    }
                    self.work_out_energy();
                    let none =
                        |(model, _): &(paramaxis_core::EnergyModel, _)| model.spaces.is_empty();
                    if self.review.year.as_ref().is_some_and(none) {
                        self.notice = Some("There are no enclosed rooms yet.".into());
                    }
                }
                Err(problem) => self.notice = Some(problem),
            },
            Message::DeleteEnergy => {
                let settings = paramaxis_core::EnergySettings {
                    created: false,
                    ..self.doc.energy()
                };
                self.change("Delete Energy Model", |t| t.set_energy(settings));
                self.work_out_energy();
            }
            Message::ExportEnergy => {
                if let Some(results) = &self.review.year {
                    let (name, when) = (self.files.name(), timestamp(SystemTime::now()));
                    let settings = self.doc.energy();
                    let page = review::energy_report(&self.doc, &name, &when, &settings, results);
                    return save_page(format!("{name} energy"), page);
                }
            }
            Message::ExportGbxml => {
                if let Some((model, _)) = &self.review.year {
                    let name = self.files.name();
                    let settings = self.doc.energy();
                    let text = write_gbxml(&self.doc, model, &settings, &name);
                    return sheet::save(name, "gbXML model", "xml", text.into_bytes())
                        .map(AppMessage::Exported);
                }
            }
            Message::Frame(message) => self.update_frame(message),
            Message::ExportFrame => {
                if let Some(analysis) = &self.review.frame.analysis {
                    let (name, when) = (self.files.name(), timestamp(SystemTime::now()));
                    let joints = (&self.review.frame.joints, &self.review.frame.rules);
                    let page = review::frame_report(&self.doc, &name, &when, joints, analysis);
                    return save_page(format!("{name} structure"), page);
                }
            }
            Message::ExportLoads => match self.review.climate() {
                Ok(climate) => {
                    let (name, when) = (self.files.name(), timestamp(SystemTime::now()));
                    let loads = &self.review.loads;
                    let page = review::load_report(&self.doc, &name, &when, &climate, loads);
                    return save_page(format!("{name} heating and cooling"), page);
                }
                Err(problem) => self.notice = Some(problem),
            },
            Message::SetFlows => {
                let flows = std::mem::take(&mut self.review.flows);
                let mut changed = 0;
                self.change("Flows", |t| {
                    changed = t.set_flows(&flows)?;
                    Ok(())
                });
                self.review.flows = flows;
                if self.notice.is_none() {
                    self.review.page = None;
                    self.notice = Some(format!("Changed the flow of {changed} runs."));
                }
            }
            Message::Comment(typed) => self.review.comment = typed,
            Message::User(typed) => self.review.user = typed,
            Message::Workset(typed) => self.review.workset = typed,
            Message::Bearings(message) => self.review.bearings.update(message),
            Message::DrawBearings => self.draw_bearings(),
            Message::AddWorkset => {
                let name = self.review.workset.trim().to_string();
                self.change("New Workset", |t| t.create_workset(&name));
                if self.notice.is_none() {
                    self.review.workset.clear();
                }
            }
            Message::RenameWorkset => {
                let name = self.review.workset.trim().to_string();
                if let Some(active) = self.doc.working_workset() {
                    self.change("Rename Workset", |t| t.rename(active, &name));
                    if self.notice.is_none() {
                        self.review.workset.clear();
                    }
                }
            }
            Message::Work(workset) => self.doc.set_working_workset(Some(workset)),
            Message::Assign(workset) => {
                let selected = self.view.selected.clone();
                self.change("Workset", |t| t.assign_workset(&selected, workset));
            }
            Message::Claim(workset, keep) => {
                let done = self.with_central(|app, central| {
                    let mut doc = app.doc.clone();
                    doc.claim(central, workset, keep)
                        .map_err(|e| e.to_string())?;
                    Ok((Some(central.clone()), doc, ()))
                });
                self.tell(done.map(|()| match keep {
                    true => "That workset is now yours alone.".into(),
                    false => "Anyone can change that workset now.".into(),
                }));
            }
            Message::Share | Message::Copy => {
                let done = self.start_copy(matches!(message, Message::Share));
                self.tell(done);
            }
            Message::Synchronise => {
                let (when, comment) = (timestamp(SystemTime::now()), self.review.comment.clone());
                let done = self.with_central(|app, central| {
                    let local = app.doc.sharing().and_then(|s| s.local.as_ref());
                    back_up(Path::new(local.map_or("", |l| l.central.as_str())))?;
                    let both = app.doc.synchronise(central, &when, comment.trim());
                    let (central, copy, merge) = both.map_err(|e| e.to_string())?;
                    Ok((Some(central), copy, merge))
                });
                if done.is_ok() {
                    self.review.comment.clear();
                }
                self.tell(done.map(|merge| format!("Synchronised: {}.", outcome(&merge))));
            }
            Message::Borrow => {
                let ids = self.view.selected.as_ref().clone();
                let count = ids.len();
                let done = self.with_central(|app, central| {
                    let mut doc = app.doc.clone();
                    doc.borrow_elements(central, &ids)
                        .map_err(|e| e.to_string())?;
                    Ok((Some(central.clone()), doc, ()))
                });
                self.tell(done.map(|()| format!("Borrowed {count} until you next synchronise.")));
            }
            Message::CloseWorkset(workset, closed) => {
                self.doc.close_workset(workset, closed);
                self.model_changed();
            }
            Message::ListBackups => {
                let local = self.doc.sharing().and_then(|s| s.local.as_ref());
                let central = local.map(|l| PathBuf::from(&l.central));
                let central = central.or_else(|| self.files.path().map(Path::to_path_buf));
                self.review.backups = central.map(|c| backups_of(&c)).unwrap_or_default();
                self.review.page = Some(Page::Backups);
            }
            Message::OpenBackup(path) => {
                if self.files.is_modified(&self.doc) {
                    self.tell(Err("save your own work first".into()));
                    return Task::none();
                }
                let opened = files::read_project(&path)
                    .and_then(|doc| doc.unshared().map_err(|e| e.to_string()));
                match opened {
                    Ok(doc) => {
                        let name = path.file_stem().unwrap_or_default().to_string_lossy();
                        let files = files::Files::unsaved(&doc, format!("Backup {name}"));
                        self.replace_document(doc, files);
                        self.reload_links();
                        self.notice =
                            Some("This is a project of its own now. Save it to keep it.".into());
                    }
                    Err(problem) => self.tell(Err(problem)),
                }
            }
            Message::Reload => {
                let done = self.with_central(|app, central| {
                    let (copy, merge) = app.doc.reload(central).map_err(|e| e.to_string())?;
                    Ok((None, copy, merge))
                });
                self.tell(done.map(|merge| format!("Reloaded: {}.", outcome(&merge))));
            }
            Message::Close => self.review.page = None,
        }
        Task::none()
    }

    pub fn open_review(&mut self, page: Page) {
        self.apply_drafts();
        match page {
            Page::Faults => self.review.faults = self.doc.faults(&self.model),
            Page::Flows => self.review.flows = self.doc.flows(&self.model),
            Page::Loads => {
                self.review.fill_energy(self.doc.energy());
                self.work_out_loads();
            }
            Page::Energy => {
                self.review.fill_energy(self.doc.energy());
                self.work_out_energy();
            }
            Page::Frame => self.review.frame.analysis = None,
            // It opens once a file has been read.
            Page::Links | Page::Shown | Page::DrawingLayers | Page::Bring | Page::Standards => {}
            Page::Sun => self.review.sun = crate::sun::Draft::new(&self.doc),
            Page::Styles => self.review.styles = Default::default(),
            Page::LinePatterns => {
                self.review.line_patterns = crate::line_patterns::Draft::new(&self.doc);
            }
            Page::ElementGraphics => self.open_element_graphics(),
            Page::Purge => self.open_purge(),
            Page::Shortcuts => self.open_shortcuts(),
            Page::LineWeights => {
                let weights = self.doc.line_weights();
                self.review.line_weights = crate::line_weights::Draft::new(weights);
            }
            Page::Revisions => self.review.revisions = crate::revisions::Draft::new(&self.doc),
            Page::Detail => self.review.detail = crate::detail_levels::Draft::new(&self.doc),
            Page::Ifc => {
                self.review.ifc = Default::default();
                self.find_left_out();
            }
            Page::Measuring => self.review.measuring = Default::default(),
            Page::CadSetups => self.review.cad = Default::default(),
            // It opens only if there is something to tag.
            Page::Tags => return self.ask_for_tags(),
            Page::Parameters => self.review.parameters = Default::default(),
            Page::Globals => self.review.globals = Default::default(),
            Page::Underlay => {
                self.review.underlay = crate::underlay::Draft(self.doc.underlay_style());
            }
            Page::ModelText => self.edit_model_text(),
            Page::Note => self.edit_note(),
            Page::Referring => self.find_referring(),
            Page::Keynotes => self.open_keynotes(),
            // It looks for printers, so has a message of its own.
            Page::Print => {}
            Page::Paste => self.review.pasting = Default::default(),
            Page::BoxSize => {
                let around = self.usual_section_box();
                self.review.box_size = crate::box_size::Draft::new(around);
            }
            Page::Coordinates => self.open_coordinates(),
            Page::Templates => self.open_templates(),
            Page::Materials => self.open_materials(),
            Page::ColorSchemes => self.open_color_schemes(),
            Page::Patterns => self.open_patterns(None, None),
            Page::WorkPlane => self.review.plane = crate::work_plane::Draft::new(self),
            Page::Browsing => {
                self.review.browsing = crate::browsing::Draft::new(&self.doc, Shelf::Views);
            }
            // What was found may not be there any more.
            Page::Clashes => self.review.clashes = None,
            Page::Bearings => {
                let selected: Vec<_> = self.view.selected.iter().copied().collect();
                let one = match selected[..] {
                    [one] => self.doc.property_sides(one).is_ok().then_some(one),
                    _ => None,
                };
                self.review.bearings = crate::bearings::Draft::new(&self.doc, one);
            }
            Page::Panels | Page::Columns | Page::Worksets | Page::Backups => {}
        }
        self.review.page = Some(page);
    }

    /// Reads linked files again. Gives what is wrong with any that cannot be.
    pub fn reload_links(&mut self) -> Vec<String> {
        let mut drawings = self.doc.drawings().into_iter();
        if self.doc.links().is_empty() && drawings.all(|(_, path)| path.is_none()) {
            return vec![];
        }
        let path = self.files.path().map(Path::to_path_buf);
        self.scans = find_clouds(&self.doc, path.as_deref());
        let problems = read_links(&mut self.doc, path.as_deref());
        self.model_changed();
        problems
    }

    /// Puts a drawing on the level of the plan in front, to follow its file.
    fn link_drawing(&mut self, path: &Path) {
        let Some(plan) = self.front_plan() else {
            self.notice = Some("Open a plan to put the drawing in.".into());
            return;
        };
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let read = fs::read(path).map_err(|e| e.to_string());
        let read = match read.and_then(|bytes| paramaxis_exchange::read_cad(bytes, &name)) {
            Ok(read) => read,
            Err(problem) => {
                self.notice = Some(format!("Not linked: {problem}"));
                return;
            }
        };
        let (level, shown) = (self.plans[&plan].level(), path.to_string_lossy());
        self.change("Link Drawing", |t| {
            t.link_drawing(level, Point2::new(0.0, 0.0), read.drawing, &shown)
        });
        if self.notice.is_none() {
            let what = format!("Linked {name}");
            self.notice = Some(crate::exchange::summary(&what, &read.notes));
        }
    }

    fn link(&mut self, path: &Path) {
        let same = |p: &Path| fs::canonicalize(p).ok();
        if self.files.path().is_some_and(|own| same(own) == same(path)) {
            self.notice = Some("A project cannot be linked to itself.".into());
            return;
        }
        let extension = path.extension().unwrap_or_default();
        if ["dwg", "dxf"]
            .iter()
            .any(|e| extension.eq_ignore_ascii_case(e))
        {
            return self.link_drawing(path);
        }
        if ["rcp", "rcs"]
            .iter()
            .any(|e| extension.eq_ignore_ascii_case(e))
        {
            self.notice = Some(
                "Not linked: that is a closed format. Export the scan as E57 from the program \
                 that made it."
                    .into(),
            );
            return;
        }
        let is_cloud = paramaxis_core::is_cloud(&path.to_string_lossy());
        if !is_cloud && let Err(problem) = files::read_project(path) {
            self.notice = Some(format!("Not linked: {problem}"));
            return;
        }
        // At the lowest level, so that heights in both mean the same.
        let mut levels = self.doc.levels();
        let height = |l: &ElementId| self.doc.elevation(*l).unwrap_or_default().abs();
        levels.sort_by(|a, b| height(a).total_cmp(&height(b)));
        let base = self.doc.elevation(levels[0]).unwrap_or_default();
        let shown = path.to_string_lossy();
        let mut made = None;
        self.change("Link Project", |t| {
            let link = t.create_link(levels[0], Point2::new(0.0, 0.0), &shown)?;
            made = Some(link);
            t.set_parameter(link, BuiltIn::HeightOffset, Value::Length(-base))
        });
        if self.notice.is_none() {
            let problems = self.reload_links();
            // Both know where they are, so it goes there.
            let by_survey = made.filter(|link| self.doc.shares_coordinates(*link));
            if let Some(link) = by_survey {
                self.change("Place by Survey", |t| t.place_by_survey(link));
            }
            self.notice = Some(match problems.first() {
                None if by_survey.is_some() => {
                    format!("Linked {shown}, where its survey point says.")
                }
                None if is_cloud => format!("Reading {shown}. It may take a while."),
                None => format!("Linked {shown}, origin to origin. It can be moved and turned."),
                Some(problem) => problem.clone(),
            });
        }
    }

    fn update_frame(&mut self, message: FrameMessage) {
        use FrameMessage as F;
        let draft = &mut self.review.frame;
        match message {
            F::BeamsPinned(on) => draft.joints.beams_pinned = on,
            F::FeetFixed(on) => draft.joints.feet_fixed = on,
            F::Grade(grade) => {
                draft.rules.steel.grade = grade;
                return;
            }
            F::Concrete(grade) => {
                draft.rules.concrete = grade;
                return;
            }
            F::Timber(grade) => {
                draft.rules.timber = grade;
                return;
            }
            F::Restrained(on) => {
                draft.rules.steel.restrained = on;
                return;
            }
            F::Case(case) => draft.case = Some(case),
            F::Direction(direction) => draft.direction = direction,
            F::Point(on) => draft.point = on,
            F::Force(typed) => draft.force = typed,
            F::At(typed) => draft.at = typed,
            F::Combination(typed) => draft.combination = typed,
            F::Factors(typed) => draft.factors = typed,
            F::Show(id) => {
                draft.shown = Some(id);
                return;
            }
            F::WorkOut => {
                let joints = draft.joints;
                let analysis = self.doc.analyse(&self.model, &joints);
                self.review.frame.analysis = Some(analysis);
                return;
            }
            F::Remove(load) => self.change("Remove Load", |t| t.delete(load)),
            F::AddCase => {
                let name = draft.combination.trim().to_string();
                self.change("Load Case", |t| t.create_load_case(&name, false));
                if self.notice.is_none() {
                    self.review.frame.combination.clear();
                }
            }
            F::SetCombination => {
                let (name, factors) = (draft.combination.trim().to_string(), draft.factors.clone());
                self.change("Combination", |t| t.set_combination(&name, &factors));
            }
            F::Add => {
                let cases = self.doc.load_cases();
                let case = draft.case.filter(|c| cases.iter().any(|(id, _)| id == c));
                let usual = cases.get(1).or(cases.first()).map(|(id, _)| *id);
                let (Some(case), Some(kind)) = (case.or(usual), draft.kind()) else {
                    return;
                };
                let direction = draft.direction;
                let selected = self.view.selected.clone();
                self.change("Load", |t| {
                    for member in selected.iter().copied() {
                        t.create_load(Load {
                            member,
                            case,
                            kind,
                            direction,
                        })?;
                    }
                    Ok(())
                });
            }
        }
        // They no longer say what the results are of.
        self.review.frame.analysis = None;
    }

    /// The energy model of the rooms as they are, if the project has one.
    fn work_out_energy(&mut self) {
        let settings = self.doc.energy();
        self.review.year = settings.created.then(|| {
            let model = self.doc.energy_model(&self.model, &settings);
            let year = model.year(&settings);
            (model, year)
        });
    }

    fn work_out_loads(&mut self) {
        match self.review.climate() {
            Ok(climate) => {
                let settings = self.doc.energy();
                if climate != settings.climate {
                    let settings = paramaxis_core::EnergySettings {
                        climate,
                        ..settings
                    };
                    self.change("Energy Settings", |t| t.set_energy(settings));
                }
                self.review.loads = self.doc.room_loads(&self.model, &climate);
            }
            Err(problem) => {
                self.review.loads.clear();
                self.notice = Some(problem);
            }
        }
    }

    /// Closes the dialog to say how something went, which it would cover.
    fn tell(&mut self, done: Result<String, String>) {
        self.review.page = None;
        self.notice = Some(done.unwrap_or_else(|problem| format!("Not done: {problem}")));
    }

    /// Selects things and looks at them from close by.
    fn show(&mut self, ids: &[ElementId]) {
        self.review.page = None;
        self.run(Command::Select);
        self.set_selection(ids.iter().copied().collect());
        let clashes = self.review.clashes.iter().flatten();
        let clash = clashes.into_iter().find(|c| c.pair == *ids);
        let found = clash.map(|c| (c.at, c.elevation));
        let found = found.or_else(|| {
            if let Some(room) = self.model.rooms().get(&ids[0]) {
                return Some((room.position, (room.bottom + room.top) / 2.0));
            }
            let place = self.model.components().get(&ids[0])?;
            let points = self.doc.plan_extent(ids[0]);
            let (low, high) = place.extent();
            Some((*points.first()?, (low + high) / 2.0))
        });
        if let Some((at, elevation)) = found {
            self.look_at(at, elevation);
        }
    }

    fn draw_bearings(&mut self) {
        let sides = match self.review.bearings.read() {
            Ok(sides) => sides,
            Err(why) => {
                self.notice = Some(format!("Not drawn: {why}"));
                return;
            }
        };
        self.notice = None;
        let mut gap = 0.0;
        match self.review.bearings.editing {
            Some(id) => self.change("Property Line Sides", |t| {
                gap = t.set_property_sides(id, sides)?;
                Ok(())
            }),
            None => {
                let plan = self.front_plan().and_then(|v| self.plans.get(&v));
                let level = plan.map_or_else(|| self.doc.levels()[0], |p| p.level());
                let from = Point2::new(0.0, 0.0);
                self.change("Property Line", |t| {
                    let (id, short) = t.create_property_line_from(level, from, sides)?;
                    gap = short;
                    Ok(id)
                });
            }
        }
        match self.notice.take() {
            Some(problem) => self.notice = Some(format!("Not drawn: {problem}")),
            None => {
                self.notice = Some(format!("The sides close to within {gap:.0} mm."));
                self.review.page = None;
            }
        }
    }

    /// Makes ground from the places in a survey, in metres.
    pub fn place_survey(&mut self, text: &str) {
        self.notice = None;
        let plan = self.front_plan().and_then(|v| self.plans.get(&v));
        let level = plan.map_or_else(|| self.doc.levels()[0], |p| p.level());
        let mut places = match read_survey(text, 1000.0) {
            Ok(places) => places,
            Err(error) => {
                self.notice = Some(format!("Not imported: {error}"));
                return;
            }
        };
        let least = |of: fn(&(Point2, f64)) -> f64| places.iter().map(of).fold(f64::MAX, f64::min);
        let (x, y, z) = (least(|p| p.0.x), least(|p| p.0.y), least(|p| p.1));
        // Places on a national grid would be hundreds of kilometres away.
        let far = x.abs().max(y.abs()) > 1e7;
        if far {
            for (p, height) in &mut places {
                *p = Point2::new(p.x - x, p.y - y);
                *height -= z;
            }
        }
        let (outline, count) = (outline_round(&places), places.len());
        self.change("Ground from Survey", |t| {
            t.create_terrain(level, outline, places)
        });
        if self.notice.is_none() {
            let moved = format!(
                " It was far away, so {:.2} east, {:.2} north and {:.2} up became the origin.",
                x / 1000.0,
                y / 1000.0,
                z / 1000.0
            );
            self.notice = Some(format!(
                "Made ground from {count} places, taken as metres.{}",
                if far { moved } else { String::new() }
            ));
        }
    }

    /// Compares the two pieces of ground selected.
    pub fn cut_and_fill(&mut self) {
        let selected: Vec<_> = self.view.selected.iter().copied().collect();
        let [a, b] = selected[..] else {
            self.notice = Some("Select the old ground and the new, and nothing else.".into());
            return;
        };
        // The older one was made first, unless the phases say otherwise.
        let phase = |id| match self
            .doc
            .parameter(id, BuiltIn::PhaseCreated)
            .map(|p| p.value)
        {
            Ok(Some(Value::Element(Some(phase)))) => {
                self.doc.phases().iter().position(|p| *p == phase)
            }
            _ => None,
        };
        let (old, new) = if phase(a) > phase(b) { (b, a) } else { (a, b) };
        self.notice = Some(match self.doc.cut_and_fill(old, new) {
            Ok((cut, fill)) => format!(
                "From {old} to {new}: cut {:.1} m³, fill {:.1} m³, net {:+.1} m³.",
                cut / 1e9,
                fill / 1e9,
                (fill - cut) / 1e9
            ),
            Err(_) => "Select two pieces of ground.".into(),
        });
    }

    /// Where this is saved, if it is as it is here.
    fn saved(&mut self) -> Result<PathBuf, String> {
        self.apply_drafts();
        let path = self.files.path().ok_or("save the project first")?;
        if self.files.is_stale() {
            return Err("something else has changed this file since it was opened".into());
        }
        Ok(path.to_path_buf())
    }

    /// Makes a copy of the central file to work in, sharing the project first
    /// if it is not yet.
    fn start_copy(&mut self, share: bool) -> Result<String, String> {
        let path = self.saved()?;
        if self.files.is_modified(&self.doc) {
            return Err("save the project first".into());
        }
        let user = self.review.user.trim().to_string();
        let own = copy_of(&path, &user);
        if own.exists() {
            return Err(format!("there is a copy already: {}", own.display()));
        }
        let lock = Lock::on(&path)?;
        let mut central = files::read_project(&path)?;
        if share {
            central.share().map_err(|e| e.to_string())?;
        }
        let place = fs::canonicalize(&path).unwrap_or(path.clone());
        let copy = central.make_local(&user, &place.to_string_lossy());
        let copy = copy.map_err(|e| e.to_string())?;
        files::write_project(&path, &central)?;
        files::write_project(&own, &copy)?;
        drop(lock);
        self.adopt(copy);
        self.files.saved_as(own.clone(), &self.doc);
        Ok(format!("Now working in {}", own.display()))
    }

    /// Does something with this copy and the central file, and saves what
    /// becomes of each. If anything fails, all is as it was.
    fn with_central<T>(
        &mut self,
        work: impl FnOnce(&Self, &mut Document) -> Result<(Option<Document>, Document, T), String>,
    ) -> Result<T, String> {
        let own = self.saved()?;
        let local = self.doc.sharing().and_then(|s| s.local.as_ref());
        let local = local.ok_or("this is not a copy of a shared project")?;
        let path = PathBuf::from(&local.central);
        let lock = Lock::on(&path)?;
        let mut central = files::read_project(&path)?;
        let (central, copy, done) = work(self, &mut central)?;
        if copy.levels().is_empty() {
            return Err("between you, every level has been deleted".into());
        }
        if let Some(central) = central {
            files::write_project(&path, &central)?;
        }
        // Should this fail, synchronising again finds that there is nothing
        // left to send.
        let written = files::write_project(&own, &copy);
        drop(lock);
        self.adopt(copy);
        if written.is_ok() {
            self.files.saved_as(own, &self.doc);
        }
        written.map(|()| done)
    }

    /// Carries on with another version of the same project.
    fn adopt(&mut self, doc: Document) {
        self.run(Command::Select);
        self.doc.replace_with(doc);
        self.model_changed();
        // Someone else may have linked something.
        self.reload_links();
    }

    pub(crate) fn look_at(&mut self, at: Point2, elevation: f64) {
        let centre = self.view.scene.locate(at, elevation);
        // In metres.
        self.view.camera = Camera::fit(centre, 3.0);
        self.auto_fit = false;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use paramaxis_core::{BuildingModel, Line2, WallExtent, WallPlacement};

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn send(app: &mut App, message: Message) -> String {
        let _ = app.update(AppMessage::Review(message));
        app.notice.clone().unwrap_or_default()
    }

    fn file(app: &mut App, message: files::Message) {
        let _ = app.update(AppMessage::File(message));
    }

    fn wall(app: &mut App, y: f64) {
        let (kind, level) = (app.doc.default_wall_type(), app.doc.levels()[0]);
        let line = Line2::new(Point2::new(0.0, y), Point2::new(5000.0, y));
        let placement = WallPlacement::new(kind, level, line, WallExtent::Up(3000.0));
        app.notice = None;
        app.change("Wall", |t| t.create_wall(&placement));
        assert_eq!(app.notice, None);
    }

    fn open(path: &Path) -> App {
        let mut app = App::new(None, false);
        let doc = files::read_project(path).unwrap();
        let mut files = files::Files::new(&doc);
        files.saved_as(path.into(), &doc);
        app.replace_document(doc, files);
        app
    }

    fn start(name: &str) -> (Folder, PathBuf, App, App) {
        let folder = format!("paramaxis-share-{name}-{}", std::process::id());
        let folder = Folder(std::env::temp_dir().join(folder));
        fs::create_dir_all(&folder.0).unwrap();
        let central = folder.0.join("School.paramaxis");
        let mut ann = App::new(None, false);
        send(&mut ann, Message::User("Ann".into()));
        assert!(send(&mut ann, Message::Share).contains("save the project first"));
        file(&mut ann, files::Message::Chosen(Some(central.clone())));
        assert!(send(&mut ann, Message::Share).contains("School - Ann.paramaxis"));
        let mut bob = open(&central);
        send(&mut bob, Message::User("Bob / B".into()));
        assert!(send(&mut bob, Message::Copy).contains("School - Bob - B.paramaxis"));
        assert!(!bob.files.is_modified(&bob.doc));
        (folder, central, ann, bob)
    }

    #[test]
    fn two_people_share_a_project() {
        let (folder, central, mut ann, mut bob) = start("two");
        // There is one copy each.
        let mut again = open(&central);
        send(&mut again, Message::User("Ann".into()));
        assert!(send(&mut again, Message::Copy).contains("a copy already"));

        wall(&mut ann, 0.0);
        wall(&mut bob, 4000.0);
        send(&mut ann, Message::Comment("South wall".into()));
        let told = send(&mut ann, Message::Synchronise);
        assert_eq!(told, "Synchronised: 1 sent.");
        assert!(!ann.files.is_modified(&ann.doc));
        let told = send(&mut bob, Message::Synchronise);
        assert_eq!(told, "Synchronised: 1 sent, 1 received.");
        assert_eq!(bob.model.walls().len(), 2);
        let told = send(&mut ann, Message::Reload);
        assert_eq!(told, "Reloaded: 1 received.");
        // What is shown keeps up.
        assert_eq!(ann.model.walls().len(), 2);
        assert_eq!(ann.view.scene.len(), bob.view.scene.len());
        assert!(
            ann.doc
                .same_contents(&files::read_project(&central).unwrap())
        );
        let log = &ann.doc.sharing().unwrap().log;
        assert_eq!((log.len(), log[0].comment.as_str()), (2, "South wall"));

        // And a copy opens as it was left.
        let own = folder.0.join("School - Bob - B.paramaxis");
        let mut bob = open(&own);
        assert_eq!(bob.doc.user(), Some("Bob / B"));
        let workset = bob.doc.worksets()[1];
        assert!(send(&mut bob, Message::Claim(workset, true)).contains("yours alone"));
        assert!(send(&mut ann, Message::Claim(workset, true)).contains("Bob"));
        let files: Vec<_> = fs::read_dir(&folder.0).unwrap().collect();
        // The three projects, and the backups.
        assert_eq!(files.len(), 4, "no locks are left");
    }

    #[test]
    fn projects_are_linked_watched_and_reviewed() {
        let folder = format!("paramaxis-links-{}", std::process::id());
        let folder = Folder(std::env::temp_dir().join(folder));
        fs::create_dir_all(&folder.0).unwrap();
        let (frame, hall) = (
            folder.0.join("Frame.paramaxis"),
            folder.0.join("Hall.paramaxis"),
        );
        let mut other = App::new(None, false);
        wall(&mut other, 0.0);
        file(&mut other, files::Message::Chosen(Some(frame.clone())));
        let mut app = App::new(None, false);
        file(&mut app, files::Message::Chosen(Some(hall.clone())));
        assert!(send(&mut app, Message::Linked(Some(hall.clone()))).contains("itself"));
        assert!(send(&mut app, Message::Linked(Some(folder.0.join("no")))).contains("Not linked"));
        let told = send(&mut app, Message::Linked(Some(frame.clone())));
        assert!(told.contains("origin to origin"), "{told}");
        let link = app.doc.links()[0].0;
        assert!(app.model.components().contains_key(&link));
        assert!(send(&mut app, Message::CopyDatums(link)).contains("2 more"));
        file(&mut app, files::Message::Save);

        let top = other.doc.levels()[1];
        other.change("Raise", |t| t.move_level(top, 3300.0));
        file(&mut other, files::Message::Save);
        assert!(app.doc.drifts().is_empty());
        assert!(send(&mut app, Message::ReloadLinks).contains("up to date"));
        assert_eq!(app.doc.drifts().len(), 1);
        send(&mut app, Message::AcceptAll);
        assert!(app.doc.drifts().is_empty());
        assert_eq!(app.doc.elevation(app.doc.levels()[1]), Ok(3300.0));

        // Once both know where they are, another goes where it says.
        assert!(!app.doc.shares_coordinates(link));
        let survey = |east| paramaxis_core::SurveyPoint {
            east,
            ..Default::default()
        };
        other.change("Survey", |t| t.set_survey_point(Some(survey(500_000.0))));
        file(&mut other, files::Message::Save);
        send(&mut app, Message::ReloadLinks);
        send(&mut app, Message::TakeSurvey(link));
        assert_eq!(app.doc.survey_point(), Some(survey(500_000.0)));
        app.change("Survey", |t| t.set_survey_point(Some(survey(480_000.0))));
        let told = send(&mut app, Message::PlaceBySurvey(link));
        assert!(told.contains("coordinates say"), "{told}");
        let told = send(&mut app, Message::Linked(Some(frame.clone())));
        assert!(told.contains("survey point says"), "{told}");
        let placed = app.doc.links().into_iter().map(|(id, _)| id);
        let middles: Vec<_> = placed.map(|id| app.doc.anchor(id)).collect();
        assert_eq!(middles.len(), 2);
        assert_eq!(middles[0], middles[1], "both are twenty metres along");
        let last = app.doc.links()[1].0;
        send(&mut app, Message::Unlink(last));

        // IFC files can be linked just as well.
        let text = paramaxis_exchange::write_ifc(&other.doc, &other.model, "Frame", "now");
        let model = folder.0.join("Frame.ifc");
        fs::write(&model, text).unwrap();
        assert!(send(&mut app, Message::Linked(Some(model))).contains("survey point says"));
        let second = app.doc.links()[1].0;
        let walls = |id| app.model.components()[&id].prisms.len();
        assert_eq!(walls(second), walls(link));
        app.change("Unlink", |t| t.delete(second));

        // Both moved to another folder still find each other.
        let moved = folder.0.join("moved");
        fs::create_dir_all(&moved).unwrap();
        file(&mut app, files::Message::Save);
        for path in [&frame, &hall] {
            fs::rename(path, moved.join(path.file_name().unwrap())).unwrap();
        }
        let hall = moved.join("Hall.paramaxis");
        let opened = files::Opened {
            doc: files::read_project(&hall).unwrap(),
            path: hall.clone(),
            notes: None,
        };
        let opened = files::Message::Loaded(Ok(Some(Box::new(opened))));
        file(&mut app, opened.clone());
        assert!(app.model.components().contains_key(&link));
        assert!(
            !app.files.is_modified(&app.doc),
            "reading links changes nothing"
        );
        fs::remove_file(moved.join("Frame.paramaxis")).unwrap();
        file(&mut app, opened);
        assert!(app.notice.clone().unwrap().contains("Links not loaded"));
        assert!(app.model.components().is_empty());
    }

    #[test]
    fn things_are_borrowed_closed_and_brought_back() {
        let (_folder, central, mut ann, mut bob) = start("extras");
        wall(&mut ann, 0.0);
        send(&mut ann, Message::Synchronise);
        send(&mut bob, Message::Synchronise);
        assert_eq!(bob.model.walls().len(), 1);
        let shared: BTreeSet<_> = bob.model.walls().keys().copied().collect();
        ann.set_selection(shared.clone());
        assert!(send(&mut ann, Message::Borrow).contains("Borrowed 1"));
        bob.set_selection(shared.clone());
        assert!(send(&mut bob, Message::Borrow).contains("Ann"));
        // The active workset can be given a better name.
        send(&mut ann, Message::Workset("Shell".into()));
        send(&mut ann, Message::RenameWorkset);
        assert_eq!(
            ann.doc.name(ann.doc.working_workset().unwrap()),
            Ok("Shell")
        );
        // Told on reloading, and let go when Ann synchronises.
        send(&mut bob, Message::Reload);
        bob.change("Delete", |t| t.delete(*shared.first().unwrap()));
        assert!(bob.notice.clone().unwrap().contains("Ann has borrowed"));
        send(&mut ann, Message::Synchronise);
        send(&mut bob, Message::Reload);
        bob.notice = None;
        bob.change("Delete", |t| t.delete(*shared.first().unwrap()));
        assert_eq!(bob.notice, None);
        send(&mut bob, Message::Synchronise);

        let workset = ann.doc.worksets()[1];
        send(&mut ann, Message::CloseWorkset(workset, true));
        assert!(ann.model.walls().is_empty());
        send(&mut ann, Message::CloseWorkset(workset, false));
        assert_eq!(ann.model.walls().len(), 1);

        // Bob deleted the wall, but a backup still has it.
        let count = backups_of(&central).len();
        assert_eq!(count, 4);
        send(&mut ann, Message::ListBackups);
        let latest = ann.review.backups[0].clone();
        assert!(send(&mut ann, Message::OpenBackup(latest)).contains("of its own"));
        assert_eq!(ann.model.walls().len(), 1);
        assert!(ann.doc.sharing().is_none() && ann.doc.worksets().is_empty());
        assert!(ann.files.is_modified(&ann.doc) && ann.files.path().is_none());
        assert!(Document::from_file(&ann.doc.to_file()).is_ok());
        for _ in 0..BACKUPS {
            back_up(&central).unwrap();
        }
        assert_eq!(backups_of(&central).len(), BACKUPS);
    }

    #[test]
    fn nothing_is_lost_if_synchronising_fails() {
        let (_folder, central, mut ann, _) = start("fails");
        wall(&mut ann, 0.0);
        let lock = Lock::on(&central).unwrap();
        assert!(send(&mut ann, Message::Synchronise).contains("someone else"));
        drop(lock);
        let text = fs::read_to_string(&central).unwrap();
        fs::write(&central, "nonsense").unwrap();
        assert!(send(&mut ann, Message::Synchronise).starts_with("Not done"));
        assert_eq!(fs::read_to_string(&central).unwrap(), "nonsense");
        fs::remove_file(&central).unwrap();
        assert!(send(&mut ann, Message::Synchronise).starts_with("Not done"));
        assert!(!central.exists());
        assert_eq!(BuildingModel::new(&ann.doc).walls().len(), 1);
        assert!(ann.files.is_modified(&ann.doc));
        fs::write(&central, text).unwrap();
        assert_eq!(
            send(&mut ann, Message::Synchronise),
            "Synchronised: 1 sent."
        );
    }
}
