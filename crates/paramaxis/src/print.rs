//! Printing sheets and views, on a printer or as a PDF.

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::Arc;

use iced::widget::{
    checkbox, column, pick_list, radio, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, Task};
use paramaxis_core::{
    Document, Inks, NamedSetup, PaperSize, Placed, Point2, PrintSet, PrintSetup, Printed, Sheet,
    Turned, Viewport,
};

use crate::app::{App, Message as AppMessage};
use crate::dialog::{action, cancel, main, title};
use crate::dock::Panel;
use crate::drawing::{self, Align, Drawing, TEXT, p};
use crate::elevation::Source;
use crate::pdf::{self, Page};
use crate::review;

const TEXT_SIZE: f32 = 12.0;
/// How much paper there is round a view by itself.
const MARGIN: f64 = 10.0;
/// The scale of views that have none of their own and are on no sheet.
/// How wide a 3D view is, if the paper is as large as the drawing.
const WIDTH_3D: f64 = 400.0;

/// What is open in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Front {
    Plain(Printed),
    /// A 3D view, which is printed as it is on screen.
    Scene(Panel),
}

impl Front {
    fn name(self, doc: &Document) -> String {
        match self {
            Self::Plain(what) => name_of(doc, what),
            Self::Scene(panel) => panel.title(doc),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Range {
    #[default]
    Front,
    /// Only what can be seen of it.
    Seen,
    Chosen,
}

/// What is typed, until it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Zoom,
    Across,
    Up,
    Copies,
    Set,
    Setup,
}

/// Where it goes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum To {
    #[default]
    Pdf,
    Printer(String),
}

impl std::fmt::Display for To {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pdf => f.write_str("PDF file"),
            Self::Printer(name) => f.write_str(&name.replace('_', " ")),
        }
    }
}

/// The printers there are, and the one that is usually used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Printers {
    names: Vec<String>,
    usual: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Draft {
    front: Option<Front>,
    /// `None` while they are looked for.
    printers: Option<Printers>,
    /// `None` until it is chosen, or the usual printer is found.
    to: Option<To>,
    apart: bool,
    range: Range,
    chosen: Vec<Printed>,
    /// Whether sheets and views are listed.
    listed: [bool; 2],
    setup: PrintSetup,
    zoom: String,
    corner: [String; 2],
    copies: String,
    reversed: bool,
    collated: bool,
    /// Names to keep a set and a setup by.
    set: String,
    way: String,
    busy: bool,
    problem: Option<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            front: None,
            printers: None,
            to: None,
            apart: false,
            range: Range::Front,
            chosen: vec![],
            listed: [true, false],
            setup: PrintSetup::default(),
            zoom: "100".into(),
            corner: ["0".into(), "0".into()],
            copies: "1".into(),
            reversed: false,
            collated: true,
            set: String::new(),
            way: String::new(),
            busy: false,
            problem: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Open,
    Found(Printers),
    To(To),
    Apart(bool),
    Range(Range),
    Choose(Printed, bool),
    /// All that are listed, or none of them.
    ChooseAll(bool),
    List(usize, bool),
    Typed(Field, String),
    Paper(Option<PaperSize>),
    Turned(Turned),
    Corner(bool),
    Fit(bool),
    Inks(Inks),
    Reversed(bool),
    Collated(bool),
    UseSet(String),
    KeepSet,
    ForgetSet,
    UseSetup(String),
    KeepSetup,
    ForgetSetup,
    Preview,
    Print,
    /// What came of it, or nothing if the user thought better of it.
    Done(Result<Option<String>, String>),
    Cancel,
}

pub fn name_of(doc: &Document, what: Printed) -> String {
    let panel = match what {
        Printed::Sheet(id) => Panel::Sheet(id),
        Printed::View(view) => match view {
            Placed::Plan(id) => Panel::Plan(id),
            Placed::Elevation(facing) => Panel::Elevation(Source::Facing(facing)),
            Placed::Section(id) => Panel::Elevation(Source::Section(id)),
            Placed::Schedule(id) => return format!("Schedule: {}", Panel::Schedule(id).title(doc)),
            Placed::Saved(id) => Panel::Saved(id),
            Placed::Model => return "3D View".into(),
            Placed::Keynotes => return "Keynotes".into(),
        },
    };
    panel.title(doc)
}

/// Something to print, before it is put on paper.
struct Leaf {
    name: String,
    size: (f64, f64),
    /// The point of the drawing that is at the bottom left of it.
    low: Point2,
    drawing: Drawing,
    /// Whether there is more of the drawing than is wanted.
    cut: bool,
}

/// How large the paper is, and how the drawing goes on it.
fn lay(leaf: Leaf, setup: &PrintSetup) -> Page {
    let (w, h) = leaf.size;
    let zoom = setup.zoom.map(|z| f64::from(z) / 100.0);
    let (size, scale) = match setup.paper {
        // The paper is as large as it needs to be.
        None => {
            let scale = zoom.unwrap_or(1.0);
            ((w * scale, h * scale), scale)
        }
        Some(paper) => {
            let (long, short) = paper.size();
            let upright = match setup.turned {
                Turned::Auto => h > w,
                Turned::Portrait => true,
                Turned::Landscape => false,
            };
            let size = if upright {
                (short, long)
            } else {
                (long, short)
            };
            let fits = (size.0 / w).min(size.1 / h);
            (size, zoom.unwrap_or(fits))
        }
    };
    let corner = match (setup.paper, setup.corner) {
        (Some(_), Some(corner)) => (corner.x, corner.y),
        _ => ((size.0 - w * scale) / 2.0, (size.1 - h * scale) / 2.0),
    };
    let high = p(leaf.low.x + w, leaf.low.y + h);
    Page {
        size,
        drawing: Arc::new(leaf.drawing),
        scale,
        shift: (corner.0 - leaf.low.x * scale, corner.1 - leaf.low.y * scale),
        within: leaf.cut.then_some([leaf.low, high]),
    }
}

/// Pages that go to the printer together, and how many of each.
#[derive(Debug, PartialEq)]
struct Job {
    pages: std::ops::Range<usize>,
    copies: u32,
}

/// Splits pages up by the paper that they are on, which a printer can only be
/// told for all of what it is given.
fn jobs(sizes: &[(f64, f64)], copies: u32, collated: bool) -> Vec<Job> {
    let mut runs: Vec<std::ops::Range<usize>> = vec![];
    for (i, size) in sizes.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if media(sizes[run.start]) == media(*size) => run.end = i + 1,
            _ => runs.push(i..i + 1),
        }
    }
    // One whole set after another, which the printer does itself if it can.
    let (times, copies) = match collated && runs.len() > 1 {
        true => (copies, 1),
        false => (1, copies),
    };
    let sets = (0..times).flat_map(|_| runs.iter().cloned());
    sets.map(|pages| Job { pages, copies }).collect()
}

/// What printing systems call a size of paper.
fn media((w, h): (f64, f64)) -> String {
    let (short, long) = (w.min(h), w.max(h));
    let is = |size: &&PaperSize| {
        let (l, s) = size.size();
        (l - long).abs() < 1.0 && (s - short).abs() < 1.0
    };
    match PaperSize::ALL.iter().find(is) {
        Some(size) => {
            let (l, s) = size.size();
            format!("iso_{}_{s}x{l}mm", size.name().to_lowercase())
        }
        None => format!("Custom.{short:.0}x{long:.0}mm"),
    }
}

/// What the printing system is told.
fn arguments(printer: &str, size: (f64, f64), copies: u32, collated: bool) -> Vec<String> {
    let options = [
        format!("media={}", media(size)),
        format!("collate={collated}"),
        // As large as it was asked for, whatever the printer would rather.
        "print-scaling=none".into(),
    ];
    let mut all = vec!["-d".into(), printer.into(), "-n".into(), copies.to_string()];
    for option in options {
        all.extend(["-o".into(), option]);
    }
    all
}

/// The printers in what the printing system lists.
fn printers_in(names: &str, usual: &str) -> Printers {
    let names: Vec<String> = names
        .lines()
        .map(str::trim)
        .filter(|n| !n.is_empty() && !n.contains(char::is_whitespace))
        .map(Into::into)
        .collect();
    let usual = usual.split_once(": ").map(|(_, name)| name.trim().into());
    Printers {
        usual: usual.filter(|u| names.contains(u)),
        names,
    }
}

/// Asks the computer, which can take a while.
fn find_printers() -> Printers {
    let ask = |what: &str| {
        let mut ask = Process::new("lpstat");
        // Otherwise it would be in the user's own language.
        let told = ask.arg(what).env("LC_ALL", "C").output();
        told.map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    match cfg!(windows) {
        true => windows_printers(),
        false => printers_in(&ask("-e"), &ask("-d")),
    }
}

/// PowerShell running a few lines, with no window of its own.
fn powershell(script: &str) -> Process {
    let mut command = Process::new("powershell");
    command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    command
}

/// What Windows says it has: a printer on each line, and then the usual one.
const WINDOWS_PRINTERS: &str = "Get-Printer | ForEach-Object { $_.Name }; \
    $usual = Get-CimInstance Win32_Printer -Filter 'Default=TRUE'; \
    if ($usual) { 'usual: ' + $usual.Name }";

fn windows_printers() -> Printers {
    let told = powershell(WINDOWS_PRINTERS).output();
    let told = told.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    windows_printers_in(&told.unwrap_or_default())
}

/// The printers in what [`WINDOWS_PRINTERS`] says. Their names can have spaces.
fn windows_printers_in(said: &str) -> Printers {
    let mut names = vec![];
    let mut usual = None;
    for line in said.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line.strip_prefix("usual: ") {
            Some(name) => usual = Some(name.to_string()),
            None => names.push(line.to_string()),
        }
    }
    Printers {
        usual: usual.filter(|u| names.contains(u)),
        names,
    }
}

/// Text in single quotes for PowerShell, where a quote is written twice.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Windows prints a PDF with whatever reads them there, if that can print to
/// a printer that it is told.
fn send_on_windows(printer: &str, path: &Path) -> Result<(), String> {
    let script = format!(
        "Start-Process -FilePath {} -Verb PrintTo -ArgumentList {} -Wait",
        quoted(&path.to_string_lossy()),
        quoted(&format!("\"{printer}\""))
    );
    let told = powershell(&script).output();
    let told = told.map_err(|e| format!("Windows did not answer: {e}"))?;
    match told.status.success() {
        true => Ok(()),
        false => Err(format!(
            "{} could not be printed to: nothing on this computer prints PDFs to a printer \
             that it is told. Use Preview, and print from what opens it.",
            To::Printer(printer.into())
        )),
    }
}

/// Writes a file beside any others of that name, over none of them.
fn write_new(folder: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let name = crate::walk::plain(name);
    let mut tries = (1..1000).map(|n| match n {
        1 => folder.join(format!("{name}.pdf")),
        n => folder.join(format!("{name} {n}.pdf")),
    });
    let path = tries.find(|p| !p.exists());
    let path = path.ok_or("there are too many files of that name")?;
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Why a printer did not take something, in plain words.
fn refusal(printer: &str, why: &str) -> String {
    let name = To::Printer(printer.into());
    // What it says of a printer that it does not know.
    if why.is_empty() || why.ends_with("No such file or directory") {
        return format!("{name} cannot be found. It may be off, or on another network.");
    }
    format!(
        "{name} would not take it. {}",
        why.trim_start_matches("lp: ")
    )
}

fn send(
    printer: &str,
    name: &str,
    pages: &[Page],
    inks: Inks,
    copies: u32,
    collated: bool,
) -> Result<(), String> {
    let sizes: Vec<_> = pages.iter().map(|p| p.size).collect();
    for job in jobs(&sizes, copies, collated) {
        let size = sizes[job.pages.start];
        let bytes = pdf::write_pages(name, &pages[job.pages], inks);
        let path = write_new(&std::env::temp_dir(), "paramaxis print", &bytes)?;
        if cfg!(windows) {
            // Each copy by itself, as the reader is not told how many.
            let sent = (0..job.copies).try_for_each(|_| send_on_windows(printer, &path));
            let _ = std::fs::remove_file(&path);
            sent?;
            continue;
        }
        let mut tell = Process::new("lp");
        tell.args(arguments(printer, size, job.copies, collated));
        // It takes a copy, so this one is no longer wanted.
        let told = tell.arg(&path).output();
        let _ = std::fs::remove_file(&path);
        let told = told.map_err(|e| format!("the printing system did not answer: {e}"))?;
        if !told.status.success() {
            let why = String::from_utf8_lossy(&told.stderr).trim().to_string();
            return Err(refusal(printer, &why));
        }
    }
    Ok(())
}

impl Draft {
    fn to(&self) -> To {
        self.to.clone().unwrap_or_default()
    }

    fn lists(&self, what: &Printed) -> bool {
        self.listed[usize::from(matches!(what, Printed::View(_)))]
    }

    fn copies(&self) -> Option<u32> {
        let copies = self.copies.trim().parse().ok();
        copies.filter(|c| (1..=999).contains(c))
    }

    /// Reads what is typed into the setup.
    fn read(&mut self) -> Result<(), &'static str> {
        if self.setup.zoom.is_some() {
            let zoom = self.zoom.trim().trim_end_matches('%').trim();
            self.setup.zoom = Some(zoom.parse().map_err(|_| "type a whole number of percent")?);
        }
        if self.setup.corner.is_some() {
            let [x, y] = [0, 1].map(|i| self.corner[i].trim().parse::<f64>().ok());
            let (Some(x), Some(y)) = (x, y) else {
                return Err("type how far from the corner, in millimetres");
            };
            self.setup.corner = Some(p(x, y));
        }
        self.setup.problem().map_or(Ok(()), Err)
    }

    fn take(&mut self, setup: PrintSetup) {
        if let Some(zoom) = setup.zoom {
            self.zoom = zoom.to_string();
        }
        if let Some(corner) = setup.corner {
            self.corner = [corner.x, corner.y].map(|v| v.to_string());
        }
        self.setup = setup;
    }
}

impl App {
    pub fn open_print(&mut self) -> Task<AppMessage> {
        self.apply_drafts();
        self.notice = None;
        let front = self.in_front();
        let there = self.doc.printable();
        let draft = &mut self.review.print;
        draft.chosen.retain(|c| there.contains(c));
        draft.front = front;
        if front.is_none() {
            draft.range = Range::Chosen;
        } else if draft.range == Range::Chosen && draft.chosen.is_empty() {
            draft.range = Range::Front;
        }
        (draft.problem, draft.printers) = (None, None);
        self.review.page = Some(review::Page::Print);
        Task::future(async { done(Message::Found(find_printers())) })
    }

    fn in_front(&self) -> Option<Front> {
        if let Some(id) = self.sheet_in_hand() {
            return Some(Front::Plain(Printed::Sheet(id)));
        }
        let view = match self.active_view()? {
            Panel::Plan(id) => Placed::Plan(id),
            Panel::Elevation(Source::Facing(facing)) => Placed::Elevation(facing),
            Panel::Elevation(Source::Section(id)) => Placed::Section(id),
            panel @ (Panel::View | Panel::Saved(_)) => return Some(Front::Scene(panel)),
            _ => return None,
        };
        Some(Front::Plain(Printed::View(view)))
    }

    /// The scale that a view is drawn at by itself: as on its sheet, if it is on one.
    fn scale_alone(&self, view: Placed) -> u32 {
        self.doc.scale_of(view)
    }

    fn leaf(&self, what: Printed) -> Leaf {
        let name = name_of(&self.doc, what);
        let view = match what {
            Printed::Sheet(id) => {
                let (size, drawing) =
                    crate::sheet::on_paper(&self.doc, &self.model, &self.scene, id);
                return Leaf {
                    name,
                    size,
                    low: p(0.0, 0.0),
                    drawing,
                    cut: false,
                };
            }
            Printed::View(view) => view,
        };
        let viewport = Viewport {
            view,
            at: p(0.0, 0.0),
            scale: self.scale_alone(view),
            part: None,
        };
        let none = Sheet::default();
        let mut drawing = drawing::of(&self.doc, &self.model, &self.scene, &none, &viewport);
        if drawing.bounds().is_none() {
            let says = "(nothing to show)";
            drawing.text(p(0.0, 0.0), TEXT, says, crate::plan::INK, Align::Centre);
        }
        let (low, high) = drawing.bounds().expect("there is something on it");
        Leaf {
            name,
            size: (high.x - low.x + MARGIN * 2.0, high.y - low.y + MARGIN * 2.0),
            low: p(low.x - MARGIN, low.y - MARGIN),
            drawing,
            cut: false,
        }
    }

    /// Only as much of what is in front as can be seen of it.
    fn seen_of(&self, what: Printed) -> Leaf {
        let mut leaf = self.leaf(what);
        let seen = match what {
            Printed::Sheet(id) => self.sheets.get(&id).map(|s| {
                let size = s.seen.get();
                (s.transform(size), size, 1.0)
            }),
            Printed::View(Placed::Plan(id)) => self.plans.get(&id).map(|plan| {
                let size = plan.seen.get();
                (plan.transform(size), size, f64::from(plan.scale))
            }),
            Printed::View(view @ (Placed::Elevation(_) | Placed::Section(_))) => {
                let source = match view {
                    Placed::Section(id) => Source::Section(id),
                    Placed::Elevation(facing) => Source::Facing(facing),
                    _ => unreachable!("only those two are here"),
                };
                let scale = f64::from(self.scale_alone(view));
                self.elevations.get(&source).map(|e| {
                    let size = e.seen.get();
                    (e.transform(size), size, scale)
                })
            }
            Printed::View(_) => None,
        };
        let Some((transform, size, scale)) = seen else {
            return leaf;
        };
        let corner = |x, y| {
            let at = transform.to_model(iced::Point::new(x, y), size);
            p(at.x / scale, at.y / scale)
        };
        let (low, high) = (corner(0.0, size.height), corner(size.width, 0.0));
        // Not the empty space round it.
        let (w, h) = leaf.size;
        let end = p(leaf.low.x + w, leaf.low.y + h);
        let low = p(low.x.max(leaf.low.x), low.y.max(leaf.low.y));
        let high = p(high.x.min(end.x), high.y.min(end.y));
        if high.x > low.x && high.y > low.y {
            leaf.size = (high.x - low.x, high.y - low.y);
            (leaf.low, leaf.cut) = (low, true);
        }
        leaf
    }

    /// Everything that was asked for, each with its name and on its paper.
    pub fn printed(&self) -> Result<Vec<(String, Page)>, String> {
        let draft = &self.review.print;
        let mut leaves = match (draft.range, draft.front) {
            (Range::Chosen, _) => {
                let all = self.doc.printable().into_iter();
                let chosen = all.filter(|w| draft.chosen.contains(w));
                chosen.map(|w| self.leaf(w)).collect()
            }
            (_, None) => vec![],
            (Range::Front, Some(Front::Plain(what))) => vec![self.leaf(what)],
            (Range::Seen, Some(Front::Plain(what))) => vec![self.seen_of(what)],
            (_, Some(Front::Scene(panel))) => {
                let shot = self.shot();
                let picture = drawing::screen(&shot);
                let picture = picture.ok_or("there is no graphics processor to draw it")?;
                let (w, h) = shot.size;
                let size = (WIDTH_3D, WIDTH_3D * f64::from(h) / f64::from(w));
                vec![Leaf {
                    name: panel.title(&self.doc),
                    size,
                    low: p(0.0, 0.0),
                    drawing: Drawing::picture(picture, size),
                    cut: false,
                }]
            }
        };
        if leaves.is_empty() {
            return Err("choose some sheets or views first".into());
        }
        if draft.reversed {
            leaves.reverse();
        }
        let laid = |leaf: Leaf| (leaf.name.clone(), lay(leaf, &draft.setup));
        Ok(leaves.into_iter().map(laid).collect())
    }

    fn print(&mut self, only_look: bool) -> Task<AppMessage> {
        if let Err(problem) = self.review.print.read() {
            return self.not_printed(problem.into());
        }
        let Some(copies) = self.review.print.copies() else {
            return self.not_printed("type how many copies, from 1 to 999".into());
        };
        let pages = match self.printed() {
            Ok(pages) => pages,
            Err(problem) => return self.not_printed(problem),
        };
        let draft = &mut self.review.print;
        let (inks, collated, to) = (draft.setup.inks, draft.collated, draft.to());
        let (count, first) = (pages.len(), pages[0].0.clone());
        let name = match (count, self.files.name()) {
            (1, _) => first,
            (_, project) => project.to_string(),
        };
        let alone = |pages: Vec<(String, Page)>| -> Vec<Page> {
            pages.into_iter().map(|(_, page)| page).collect()
        };
        if only_look {
            let bytes = pdf::write_pages(&name, &alone(pages), inks);
            draft.problem = crate::sheet::print(&name, &bytes).err();
            return Task::none();
        }
        draft.problem = None;
        draft.busy = true;
        let finished = |came: Result<Option<String>, String>| done(Message::Done(came));
        match to {
            To::Printer(printer) => Task::future(async move {
                let sent = send(&printer, &name, &alone(pages), inks, copies, collated);
                let to = To::Printer(printer);
                let what = plural(count, "page");
                finished(sent.map(|()| Some(format!("Sent {what} to {to}."))))
            }),
            To::Pdf if draft.apart && count > 1 => {
                let dialog = rfd::AsyncFileDialog::new()
                    .set_title("Where to put the PDFs")
                    .pick_folder();
                Task::future(async move {
                    let Some(folder) = dialog.await else {
                        return finished(Ok(None));
                    };
                    for (name, page) in &pages {
                        let bytes = pdf::write_pages(name, std::slice::from_ref(page), inks);
                        if let Err(problem) = write_new(folder.path(), name, &bytes) {
                            return finished(Err(problem));
                        }
                    }
                    let what = plural(count, "PDF");
                    let at = folder.path().display();
                    finished(Ok(Some(format!("Saved {what} in {at}"))))
                })
            }
            To::Pdf => {
                let bytes = pdf::write_pages(&name, &alone(pages), inks);
                let name = crate::walk::plain(&name);
                crate::sheet::save(name, "PDF", "pdf", bytes).map(move |saved| {
                    finished(saved.map(|p| p.map(|p| format!("Saved {}", p.display()))))
                })
            }
        }
    }

    fn not_printed(&mut self, why: String) -> Task<AppMessage> {
        self.review.print.problem = Some(format!("Not printed: {why}."));
        Task::none()
    }

    /// Keeps the sets and setups of the project as they now are.
    fn keep_printing(
        &mut self,
        name: &str,
        edit: impl FnOnce(&mut Vec<PrintSet>, &mut Vec<NamedSetup>),
    ) {
        let mut project = self.doc.project();
        edit(&mut project.print_sets, &mut project.print_setups);
        self.change(name, |t| t.set_project(project));
    }

    pub fn update_print(&mut self, message: Message) -> Task<AppMessage> {
        let draft = &mut self.review.print;
        // Anything else is about what was wrong before.
        if !matches!(message, Message::Found(_)) {
            draft.problem = None;
        }
        match message {
            Message::Help => {}
            Message::Open => return self.open_print(),
            Message::Found(printers) => {
                let has = |name: &String| printers.names.contains(name);
                // One that has gone is no longer chosen.
                if matches!(&draft.to, Some(To::Printer(name)) if !has(name)) {
                    draft.to = None;
                }
                if draft.to.is_none() {
                    draft.to = printers.usual.clone().map(To::Printer);
                }
                draft.printers = Some(printers);
            }
            Message::To(to) => draft.to = Some(to),
            Message::Apart(apart) => draft.apart = apart,
            Message::Range(range) => draft.range = range,
            Message::Choose(what, on) => {
                draft.chosen.retain(|c| *c != what);
                if on {
                    draft.chosen.push(what);
                }
            }
            Message::ChooseAll(on) => {
                let listed = self.doc.printable().into_iter();
                let listed: Vec<_> = listed.filter(|w| draft.lists(w)).collect();
                draft.chosen.retain(|c| !listed.contains(c));
                if on {
                    draft.chosen.extend(listed);
                }
            }
            Message::List(i, on) => draft.listed[i] = on,
            Message::Typed(field, typed) => {
                *match field {
                    Field::Zoom => &mut draft.zoom,
                    Field::Across => &mut draft.corner[0],
                    Field::Up => &mut draft.corner[1],
                    Field::Copies => &mut draft.copies,
                    Field::Set => &mut draft.set,
                    Field::Setup => &mut draft.way,
                } = typed;
            }
            Message::Paper(paper) => {
                // At full size most sheets would not go on it.
                let was = std::mem::replace(&mut draft.setup.paper, paper);
                if was.is_none() && paper.is_some() {
                    draft.setup.zoom = None;
                } else if paper.is_none() {
                    draft.take(PrintSetup {
                        inks: draft.setup.inks,
                        ..PrintSetup::default()
                    });
                }
            }
            Message::Turned(turned) => draft.setup.turned = turned,
            Message::Corner(on) => draft.setup.corner = on.then(|| p(0.0, 0.0)),
            Message::Fit(on) => draft.setup.zoom = (!on).then_some(100),
            Message::Inks(inks) => draft.setup.inks = inks,
            Message::Reversed(on) => draft.reversed = on,
            Message::Collated(on) => draft.collated = on,
            Message::UseSet(name) => {
                let sets = self.doc.project().print_sets;
                if let Some(set) = sets.into_iter().find(|s| s.name == name) {
                    let there = self.doc.printable();
                    draft.chosen = set.of;
                    draft.chosen.retain(|c| there.contains(c));
                    draft.set = set.name;
                }
            }
            Message::KeepSet => {
                let name = draft.set.trim().to_string();
                let there = self.doc.printable().into_iter();
                let of = there.filter(|w| draft.chosen.contains(w)).collect();
                self.keep_printing("Save Print Set", |sets, _| {
                    match sets.iter_mut().find(|s| s.name == name) {
                        Some(set) => set.of = of,
                        None => sets.push(PrintSet { name, of }),
                    }
                });
            }
            Message::ForgetSet => {
                let name = std::mem::take(&mut draft.set);
                self.keep_printing("Delete Print Set", |sets, _| {
                    sets.retain(|s| s.name != name.trim());
                });
            }
            Message::UseSetup(name) => {
                let setups = self.doc.project().print_setups;
                if let Some(one) = setups.into_iter().find(|s| s.name == name) {
                    draft.take(one.setup);
                    draft.way = one.name;
                }
            }
            Message::KeepSetup => {
                if let Err(problem) = draft.read() {
                    draft.problem = Some(format!("Not saved: {problem}."));
                    return Task::none();
                }
                let (name, setup) = (draft.way.trim().to_string(), draft.setup);
                self.keep_printing("Save Print Setup", |_, setups| {
                    match setups.iter_mut().find(|s| s.name == name) {
                        Some(one) => one.setup = setup,
                        None => setups.push(NamedSetup { name, setup }),
                    }
                });
            }
            Message::ForgetSetup => {
                let name = std::mem::take(&mut draft.way);
                self.keep_printing("Delete Print Setup", |_, setups| {
                    setups.retain(|s| s.name != name.trim());
                });
            }
            Message::Preview => return self.print(true),
            Message::Print => return self.print(false),
            Message::Done(came) => {
                draft.busy = false;
                match came {
                    Ok(None) => {}
                    Ok(Some(says)) => {
                        self.notice = Some(says);
                        if self.review.page == Some(review::Page::Print) {
                            self.review.page = None;
                        }
                    }
                    Err(problem) if self.review.page == Some(review::Page::Print) => {
                        draft.problem = Some(format!("Not printed: {problem}"));
                    }
                    Err(problem) => self.notice = Some(format!("Not printed: {problem}")),
                }
            }
            Message::Cancel => self.review.page = None,
        }
        Task::none()
    }
}

fn done(message: Message) -> AppMessage {
    AppMessage::Review(review::Message::Print(message))
}

fn plural(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        n => format!("{n} {what}s"),
    }
}

/// Something to pick, with what it is called.
#[derive(Debug, Clone, PartialEq)]
struct Pick<T>(T, &'static str);

impl<T> std::fmt::Display for Pick<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

fn pick<'a, T: Copy + PartialEq + 'a, const N: usize>(
    all: [(T, &'static str); N],
    now: T,
    then: fn(T) -> Message,
) -> Element<'a, Message> {
    let all = all.map(|(value, name)| Pick(value, name));
    let now = all.iter().find(|p| p.0 == now).cloned();
    pick_list(all, now, move |p| then(p.0))
        .text_size(TEXT_SIZE)
        .padding([3, 8])
        .width(Fill)
        .into()
}

fn heading<'a>(words: &'a str) -> Element<'a, Message> {
    text(words).size(13).into()
}

fn faint<'a>(words: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(words).size(TEXT_SIZE).style(text::secondary).into()
}

fn tick<'a>(label: &'a str, on: bool, then: fn(bool) -> Message) -> Element<'a, Message> {
    checkbox(on)
        .label(label)
        .size(14)
        .text_size(TEXT_SIZE)
        .on_toggle(then)
        .into()
}

fn field<'a>(id: &'static str, typed: &str, width: f32, of: Field) -> Element<'a, Message> {
    text_input("", typed)
        .id(id)
        .size(TEXT_SIZE)
        .width(width)
        .on_input(move |t| Message::Typed(of, t))
        .into()
}

/// What is kept by name, and the name to keep another by.
fn kept<'a>(
    names: Vec<String>,
    (id, typed): (&'static str, &'a str),
    of: Field,
    ready: bool,
    take: fn(String) -> Message,
    [keep, forget]: [Message; 2],
) -> Element<'a, Message> {
    let name = typed.trim();
    let now = names.iter().find(|n| *n == name).cloned();
    let is_kept = now.is_some();
    let input = text_input("Name to save it by", typed)
        .id(id)
        .size(TEXT_SIZE)
        .on_input(move |t| Message::Typed(of, t));
    let list = pick_list(names, now, take)
        .placeholder("Saved ones")
        .text_size(TEXT_SIZE)
        .padding([3, 8])
        .width(120);
    row![
        list,
        input,
        action("Save", (ready && !name.is_empty()).then_some(keep)),
        action("Delete", is_kept.then_some(forget)),
    ]
    .spacing(6)
    .align_y(Center)
    .into()
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let to = draft.to();
    let is_pdf = to == To::Pdf;
    let found = draft.printers.as_ref();
    let names = found.map_or(&[][..], |p| &p.names).iter();
    let printers: Vec<_> = std::iter::once(To::Pdf)
        .chain(names.map(|n| To::Printer(n.clone())))
        .collect();
    let state = match found {
        None => "Looking for printers…",
        Some(_) if cfg!(target_os = "windows") => {
            "Save a PDF, or use Preview and print it from there."
        }
        Some(p) if p.names.is_empty() => "No printers are set up on this computer.",
        Some(_) => "",
    };
    let printer = row![
        text("Print to").size(TEXT_SIZE).width(60),
        pick_list(printers, Some(to), Message::To)
            .text_size(TEXT_SIZE)
            .padding([3, 8])
            .width(220),
        faint(state),
    ]
    .spacing(8)
    .align_y(Center);

    let range = |label: String, of: Range| {
        radio(label, of, Some(draft.range), Message::Range)
            .size(14)
            .text_size(TEXT_SIZE)
    };
    let front = draft.front.map(|front| {
        let name = front.name(doc);
        let seen = "What can be seen of it on the screen".to_string();
        column![range(name, Range::Front)]
            .push(matches!(front, Front::Plain(_)).then(|| range(seen, Range::Seen)))
            .spacing(6)
    });
    let is_list = draft.range == Range::Chosen;
    let listed: Vec<_> = doc
        .printable()
        .into_iter()
        .filter(|w| draft.lists(w))
        .collect();
    let rows = listed.into_iter().map(|what| {
        let on = draft.chosen.contains(&what);
        checkbox(on)
            .label(name_of(doc, what))
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle_maybe(is_list.then_some(move |on| Message::Choose(what, on)))
            .into()
    });
    let list = scrollable(column(rows).spacing(5).padding([4, 4]).width(Fill)).height(Fill);
    let project = doc.project();
    let sets = project.print_sets.into_iter().map(|s| s.name).collect();
    let chosen = is_list.then(|| {
        column![
            row![
                tick("Sheets", draft.listed[0], |on| Message::List(0, on)),
                tick("Views", draft.listed[1], |on| Message::List(1, on)),
                space().width(Fill),
                action("All", Some(Message::ChooseAll(true))),
                action("None", Some(Message::ChooseAll(false))),
            ]
            .spacing(10)
            .align_y(Center),
            list,
            kept(
                sets,
                ("Print set", &draft.set),
                Field::Set,
                !draft.chosen.is_empty(),
                Message::UseSet,
                [Message::KeepSet, Message::ForgetSet],
            ),
        ]
        .spacing(8)
        .height(Fill)
    });
    let label = match draft.chosen.len() {
        0 => "Sheets and views that are chosen".to_string(),
        n => format!("Sheets and views that are chosen ({n})"),
    };
    let what = column![heading("What to print")]
        .push(front)
        .push(range(label, Range::Chosen))
        .push(chosen)
        .spacing(8)
        .width(Fill)
        .height(Fill);

    let setup = &draft.setup;
    let line = |label: &'a str, value: Element<'a, Message>| {
        row![text(label).size(TEXT_SIZE).width(70), value]
            .spacing(8)
            .align_y(Center)
    };
    let papers = PaperSize::ALL.map(|s| (Some(s), s.name()));
    let mut all = [(None, "As large as the drawing"); 6];
    all[1..].copy_from_slice(&papers);
    let has_paper = setup.paper.is_some();
    let turned = [
        (Turned::Auto, "Whichever suits the drawing"),
        (Turned::Portrait, "Portrait"),
        (Turned::Landscape, "Landscape"),
    ];
    let inks = [
        (Inks::Colour, "Colour"),
        (Inks::Greys, "Greys"),
        (Inks::BlackLines, "Black lines"),
    ];
    let places = [(false, "In the middle"), (true, "From the corner")];
    let sizes = [(true, "To fit the paper"), (false, "Percent")];
    let off = setup.corner.map(|_| {
        line(
            "",
            row![
                field("Print across", &draft.corner[0], 60.0, Field::Across),
                faint("across"),
                field("Print up", &draft.corner[1], 60.0, Field::Up),
                faint("up, in mm"),
            ]
            .spacing(6)
            .align_y(Center)
            .into(),
        )
    });
    let size = row![]
        .push(has_paper.then(|| pick(sizes, setup.zoom.is_none(), Message::Fit)))
        .push(
            setup
                .zoom
                .map(|_| field("Print zoom", &draft.zoom, 60.0, Field::Zoom)),
        )
        .push((!has_paper).then(|| faint("percent")))
        .spacing(6)
        .align_y(Center);
    let setups = project.print_setups.into_iter().map(|s| s.name).collect();
    let how = column![
        heading("On the paper"),
        line("Paper", pick(all, setup.paper, Message::Paper)),
    ]
    .push(has_paper.then(|| line("Way up", pick(turned, setup.turned, Message::Turned))))
    .push(has_paper.then(|| {
        line(
            "Place",
            pick(places, setup.corner.is_some(), Message::Corner),
        )
    }))
    .push(off.filter(|_| has_paper))
    .push(line("Size", size.into()))
    .push(line("Colours", pick(inks, setup.inks, Message::Inks)))
    .push(kept(
        setups,
        ("Print setup", &draft.way),
        Field::Setup,
        true,
        Message::UseSetup,
        [Message::KeepSetup, Message::ForgetSetup],
    ))
    .push(rule::horizontal(1))
    .push(
        match is_pdf {
            true => column![
                heading("Files"),
                radio("All in one file", false, Some(draft.apart), Message::Apart)
                    .size(14)
                    .text_size(TEXT_SIZE),
                radio("A file for each", true, Some(draft.apart), Message::Apart)
                    .size(14)
                    .text_size(TEXT_SIZE),
            ],
            false => column![
                heading("Copies"),
                line(
                    "How many",
                    field("Print copies", &draft.copies, 60.0, Field::Copies)
                ),
                tick("One whole set after another", draft.collated, |on| {
                    Message::Collated(on)
                }),
            ],
        }
        .spacing(8),
    )
    .push(tick("Last page first", draft.reversed, Message::Reversed))
    .spacing(8)
    .width(Fill);

    let busy = draft.busy;
    let when = |message| (!busy).then_some(message);
    let says = match (&draft.problem, busy) {
        (Some(problem), _) => Some(text(problem).size(TEXT_SIZE).style(text::danger)),
        (None, true) => Some(text("Printing…").size(TEXT_SIZE).style(text::secondary)),
        _ => None,
    };
    column![
        title("Print", Some(Message::Cancel), Some(Message::Help)),
        printer,
        row![what, rule::vertical(1), how].spacing(16).height(Fill),
    ]
    .push(says)
    .push(
        row![
            action("Preview", when(Message::Preview)),
            space().width(Fill),
            cancel("Close", Message::Cancel),
            main(
                if is_pdf { "Save PDF…" } else { "Print" },
                when(Message::Print)
            ),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .spacing(12)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(w: f64, h: f64) -> Leaf {
        Leaf {
            name: "A".into(),
            size: (w, h),
            low: p(10.0, 20.0),
            drawing: Drawing::default(),
            cut: true,
        }
    }

    #[test]
    fn drawings_go_on_paper_as_asked() {
        // Paper as large as the drawing, and half of it.
        let page = lay(leaf(841.0, 594.0), &PrintSetup::default());
        assert_eq!((page.size, page.scale), ((841.0, 594.0), 1.0));
        assert_eq!(page.shift, (-10.0, -20.0));
        assert_eq!(page.within, Some([p(10.0, 20.0), p(851.0, 614.0)]));
        let half = PrintSetup {
            zoom: Some(50),
            ..PrintSetup::default()
        };
        assert_eq!(lay(leaf(841.0, 594.0), &half).size, (420.5, 297.0));
        // As large as fits, on whichever way up suits it.
        let fit = PrintSetup {
            paper: Some(PaperSize::A4),
            zoom: None,
            ..PrintSetup::default()
        };
        let page = lay(leaf(594.0, 420.0), &fit);
        assert_eq!((page.size, page.scale), ((297.0, 210.0), 0.5));
        assert_eq!(page.shift, (-5.0, -10.0));
        assert_eq!(lay(leaf(100.0, 200.0), &fit).size, (210.0, 297.0));
        // In the middle of paper of the wrong shape, or so far from its corner.
        let upright = PrintSetup {
            turned: Turned::Portrait,
            ..fit
        };
        let page = lay(leaf(420.0, 297.0), &upright);
        assert_eq!((page.size, page.scale), ((210.0, 297.0), 0.5));
        assert_eq!(page.shift, (-5.0, (297.0 - 148.5) / 2.0 - 10.0));
        let corner = PrintSetup {
            corner: Some(p(7.0, 8.0)),
            zoom: Some(100),
            ..upright
        };
        assert_eq!(lay(leaf(420.0, 297.0), &corner).shift, (-3.0, -12.0));
    }

    #[test]
    fn printers_are_told_each_size_of_paper() {
        let (a1, a3) = ((841.0, 594.0), (420.0, 297.0));
        let job = |pages, copies| Job { pages, copies };
        assert_eq!(jobs(&[a1, a1], 3, true), [job(0..2, 3)]);
        assert_eq!(
            jobs(&[a1, a1, a3], 2, true),
            [job(0..2, 1), job(2..3, 1), job(0..2, 1), job(2..3, 1)],
            "whole sets, one after another"
        );
        assert_eq!(jobs(&[a1, a3], 2, false), [job(0..1, 2), job(1..2, 2)]);
        assert_eq!(media(a1), "iso_a1_594x841mm");
        assert_eq!(media((210.0, 297.0)), "iso_a4_210x297mm");
        assert_eq!(media((500.4, 200.0)), "Custom.200x500mm");
        let told = arguments("Plotter", a3, 2, false).join(" ");
        assert_eq!(
            told,
            "-d Plotter -n 2 -o media=iso_a3_297x420mm -o collate=false -o print-scaling=none"
        );
    }

    #[test]
    fn printers_are_read_from_what_windows_says() {
        let said = "Microsoft Print to PDF\r\nOffice Laser (Floor 2)\r\n\r\nusual: Office Laser (Floor 2)\r\n";
        let found = windows_printers_in(said);
        assert_eq!(
            found.names,
            ["Microsoft Print to PDF", "Office Laser (Floor 2)"]
        );
        assert_eq!(found.usual.as_deref(), Some("Office Laser (Floor 2)"));
        assert_eq!(windows_printers_in("usual: Gone\n").usual, None);
        assert_eq!(
            quoted(r"C:\Users\O'Neil\a.pdf"),
            r"'C:\Users\O''Neil\a.pdf'"
        );
    }

    #[test]
    fn printers_are_read_from_what_the_computer_says() {
        let found = printers_in(
            "Office_A3\nPlotter\n",
            "system default destination: Plotter\n",
        );
        assert_eq!(found.names, ["Office_A3", "Plotter"]);
        assert_eq!(found.usual.as_deref(), Some("Plotter"));
        assert_eq!(To::Printer("Office_A3".into()).to_string(), "Office A3");
        let none = printers_in("", "no system default destination\n");
        assert_eq!(none, Printers::default());
    }

    #[test]
    fn printers_that_refuse_say_why() {
        let gone = refusal("Office_A3", "lp: No such file or directory");
        assert!(gone.starts_with("Office A3 cannot be found"), "{gone}");
        let full = refusal("Office_A3", "lp: The printer is not accepting jobs.");
        assert_eq!(
            full,
            "Office A3 would not take it. The printer is not accepting jobs."
        );
    }

    #[test]
    fn files_are_never_written_over() {
        let folder = std::env::temp_dir().join(format!("print-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = write_new(&folder, "A101: Plan", b"1").unwrap();
        let second = write_new(&folder, "A101: Plan", b"2").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"1");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
