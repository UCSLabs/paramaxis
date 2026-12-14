//! The dialog that tags everything of some kinds that a view shows and that
//! has no tag there yet.

use std::collections::{BTreeMap, BTreeSet};

use iced::widget::{checkbox, column, pick_list, radio, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    BuildingModel, Category, Document, ElementId, PasteOn as On, Point2, Result, TagTurn,
    TagsApart, Transaction,
};

use crate::app::App;
use crate::dialog::{self, cancel};
use crate::dock::Panel;
use crate::elevation::Source;

const TEXT_SIZE: f32 = 12.0;

/// One thing with no tag, and where that would go.
#[derive(Debug, Clone, Copy)]
pub struct Untagged {
    id: ElementId,
    category: Category,
    at: Point2,
    is_selected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Draft {
    on: Option<On>,
    scale: u32,
    all: Vec<Untagged>,
    chosen: BTreeMap<Category, Row>,
    only_selected: bool,
    leader: bool,
    /// Whether they are kept off each other and off other writing.
    apart: bool,
    /// Whether those of long things run along them.
    along: bool,
    /// How long those are, in millimetres on paper.
    length: String,
}

#[derive(Debug, Clone, Copy, Default)]
struct Row {
    on: bool,
    /// The type of tag. The last one used for these if left alone.
    kind: Option<ElementId>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Tick(Category, bool),
    Kind(Category, Kind),
    OnlySelected(bool),
    Leader(bool),
    Apart(bool),
    Along(bool),
    Length(String),
    Done,
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Kind(Option<ElementId>, String);

impl Kind {
    pub fn of(doc: &Document, id: ElementId) -> Self {
        Self(Some(id), doc.name(id).unwrap_or_default().into())
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

impl Draft {
    fn new((on, scale): (On, u32), all: Vec<Untagged>) -> Self {
        let mut chosen: BTreeMap<Category, Row> = BTreeMap::new();
        for one in &all {
            chosen.entry(one.category).or_default();
        }
        // What is nearly always wanted, or else whatever there is.
        let usual =
            |c: &Category| matches!(c, Category::Doors | Category::Windows | Category::Rooms);
        let any = chosen.keys().any(usual);
        let only_one = chosen.len() == 1;
        for (category, row) in &mut chosen {
            row.on = usual(category) || (!any && only_one);
        }
        Self {
            on: Some(on),
            scale,
            chosen,
            only_selected: all.iter().any(|one| one.is_selected),
            all,
            leader: false,
            apart: true,
            along: true,
            length: "10".into(),
        }
    }

    /// Those that are in question, of one kind.
    pub fn of(&self, category: Category) -> impl Iterator<Item = &Untagged> {
        let all = self.all.iter().filter(move |one| one.category == category);
        all.filter(|one| one.is_selected || !self.only_selected)
    }

    fn wanted(&self) -> impl Iterator<Item = (&Untagged, Option<ElementId>)> {
        let chosen = self.chosen.iter().filter(|(_, row)| row.on);
        chosen.flat_map(|(category, row)| self.of(*category).map(|one| (one, row.kind)))
    }

    fn reach(&self) -> Option<f64> {
        let length = crate::tool_options::length_of(&self.length)?;
        (1.0..=200.0).contains(&length).then_some(length)
    }
}

/// Whether things of a kind are usually much longer than they are wide.
fn is_long(category: Category) -> bool {
    use Category as C;
    matches!(
        category,
        C::Walls
            | C::StructuralFraming
            | C::Railings
            | C::Ducts
            | C::Pipes
            | C::CableTrays
            | C::Conduits
    )
}

impl App {
    /// Asks which of what the view in front shows is to have a tag.
    pub fn ask_for_tags(&mut self) {
        let selected = &self.view.selected;
        let found = if let Some((view, plan)) = self
            .active_plan()
            .and_then(|v| Some((v, self.plans.get(&v)?)))
        {
            let tagged = self.doc.tagged(view);
            let all = plan.taggables(&self.doc).into_iter();
            Some((
                (On::Plan(view), plan.scale),
                all.filter(|(id, _)| !tagged.contains(id))
                    .collect::<Vec<_>>(),
            ))
        } else {
            let mut open = self.dock.open_elevations().into_iter();
            let source = open.find(|s| self.dock.is_visible(Panel::Elevation(*s)));
            source.and_then(|source| {
                let elevation = self.elevations.get(&source)?;
                let side = elevation.side()?;
                let (model, scene) = match self.partial.get(&source) {
                    Some((model, scene)) => (model, scene),
                    None => (&self.model, &self.scene),
                };
                let tagged = self.doc.tagged_on(side);
                let mut seen = elevation.taggables((&self.doc, model), scene);
                let middle =
                    |[a, b]: [Point2; 2]| Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                let rooms = self.doc.rooms_cut(side, model).into_iter();
                seen.extend(rooms.filter_map(|(id, parts)| {
                    let mut places = parts.into_iter().map(middle);
                    Some((id, places.find(|at| elevation.keeps(*at))?))
                }));
                seen.retain(|(id, _)| !tagged.contains(id));
                Some(((On::Side(side), elevation.scale), seen))
            })
        };
        let Some((on, all)) = found else {
            self.notice =
                Some("Open a plan, an elevation or a section to tag what is in it.".into());
            return;
        };
        let all = all.into_iter().filter_map(|(id, at)| {
            Some(Untagged {
                id,
                category: self.doc.category(id).ok()?,
                at,
                is_selected: selected.contains(&id),
            })
        });
        let all: Vec<_> = all.collect();
        if all.is_empty() {
            self.review.page = None;
            self.notice = Some("Everything here that can have a tag already has one.".into());
            return;
        }
        self.review.tags = Draft::new(on, all);
        self.review.page = Some(crate::review::Page::Tags);
    }

    pub fn update_tag_all(&mut self, message: Message) {
        let draft = &mut self.review.tags;
        match message {
            Message::Help => {}
            Message::Tick(category, on) => draft.chosen.entry(category).or_default().on = on,
            Message::Kind(category, Kind(kind, _)) => {
                let row = draft.chosen.entry(category).or_default();
                (row.kind, row.on) = (kind, true);
            }
            Message::OnlySelected(on) => draft.only_selected = on,
            Message::Leader(on) => draft.leader = on,
            Message::Along(on) => draft.along = on,
            Message::Apart(on) => draft.apart = on,
            Message::Length(typed) => draft.length = typed,
            Message::Cancel => self.review.page = None,
            Message::Done => {
                let Some(on) = draft.on else { return };
                // Up to the right, so that none of them covers what it is about.
                let out = match draft.leader {
                    true => draft.reach().unwrap_or(10.0) * f64::from(draft.scale) / 2_f64.sqrt(),
                    false => 0.0,
                };
                let (leader, apart) = (draft.leader, draft.apart);
                let wanted = draft.wanted();
                let wanted: Vec<_> = wanted
                    .map(|(one, kind)| {
                        let at = Point2::new(one.at.x + out, one.at.y + out);
                        let turn = match draft.along && is_long(one.category) {
                            true => TagTurn::Along,
                            false => TagTurn::Horizontal,
                        };
                        (one.id, at, kind, turn)
                    })
                    .collect();
                let count = wanted.len();
                self.review.page = None;
                if count == 0 {
                    return;
                }
                self.notice = None;
                let mut kept = TagsApart::default();
                self.change_tags("Tag All", on, |t, model| {
                    let mut made = BTreeSet::new();
                    for (target, at, kind, turn) in wanted {
                        let tag = match on {
                            On::Plan(view) => {
                                let tag = t.create_tag(view, target, at, leader)?;
                                t.set_tag_turn(tag, turn)?;
                                tag
                            }
                            On::Side(side) => {
                                let tag = paramaxis_core::Draft::Tag {
                                    target,
                                    at,
                                    leader,
                                    turn,
                                    line: Default::default(),
                                    also: vec![],
                                };
                                t.create_draft_on(side, tag)?
                            }
                        };
                        if let Some(kind) = kind {
                            t.change_type(tag, kind)?;
                        }
                        made.insert(tag);
                    }
                    if apart {
                        kept = t.keep_tags_apart(on, &made, model)?;
                    }
                    Ok(())
                });
                if self.notice.is_none() {
                    let s = if count == 1 { "" } else { "s" };
                    let left = left_over(kept.left);
                    self.notice = Some(format!("Added {count} tag{s}.{left}"));
                }
            }
        }
    }
}

/// What to say of tags that there is no room for.
fn left_over(count: usize) -> String {
    match count {
        0 => String::new(),
        1 => " One is still on other writing, as there is no room near it.".into(),
        n => format!(" {n} are still on other writing, as there is no room near them."),
    }
}

impl App {
    /// The plan, elevation or section in front.
    fn written_view(&self) -> Option<On> {
        if let Some(view) = self.active_plan() {
            return Some(On::Plan(view));
        }
        let mut open = self.dock.open_elevations().into_iter();
        let source = open.find(|s| self.dock.is_visible(Panel::Elevation(*s)))?;
        self.elevations.get(&source)?.side().map(On::Side)
    }

    /// Changes tags on a view, knowing the model as that view shows it.
    fn change_tags(
        &mut self,
        name: &str,
        on: On,
        edit: impl FnOnce(&mut Transaction<'_>, &BuildingModel) -> Result<()>,
    ) {
        let partial = match on {
            On::Plan(view) => {
                let moment = self.doc.moment_of(view);
                moment.and_then(|m| self.moments.get(&m))
            }
            On::Side(side) => {
                let partial = Source::of(side).and_then(|s| self.partial.get(&s));
                partial.map(|(model, _)| model)
            }
        };
        let model = partial.unwrap_or(&self.model);
        match self.doc.transact(name, |t| edit(t, model)) {
            Ok(()) => self.model_changed(),
            Err(error) => self.notice = Some(format!("Not changed: {error}")),
        }
    }

    /// Moves the tags that are selected, or else all in the view in front, off
    /// each other and off other writing.
    pub fn arrange_tags(&mut self) {
        let Some(on) = self.written_view() else {
            self.notice =
                Some("Open a plan, an elevation or a section to arrange its tags.".into());
            return;
        };
        let all = self.doc.tags_on(on);
        let is_chosen = |id: &ElementId| self.view.selected.contains(id);
        let any = all.iter().any(is_chosen);
        let tags: BTreeSet<_> = all.into_iter().filter(|id| !any || is_chosen(id)).collect();
        if tags.is_empty() {
            self.notice = Some("There are no tags here.".into());
            return;
        }
        self.notice = None;
        let mut kept = TagsApart::default();
        self.change_tags("Arrange Tags", on, |t, model| {
            kept = t.keep_tags_apart(on, &tags, model)?;
            Ok(())
        });
        if self.notice.is_none() {
            let left = left_over(kept.left);
            self.notice = Some(match kept.moved {
                0 if kept.left == 0 => "Every tag is clear of other writing already.".into(),
                0 => left.trim_start().into(),
                1 => format!("Moved 1 tag.{left}"),
                n => format!("Moved {n} tags.{left}"),
            });
        }
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let types = doc.types_in(Category::Tags).into_iter();
    let types = types.map(|id| Kind::of(doc, id));
    let usual = Kind(None, "As the last one".into());
    let kinds: Vec<_> = [usual].into_iter().chain(types).collect();
    let rows = draft.chosen.iter().map(|(category, chosen)| {
        let category = *category;
        let current = kinds.iter().find(|k| k.0 == chosen.kind).cloned();
        row![
            checkbox(chosen.on)
                .label(category.name())
                .size(14)
                .text_size(TEXT_SIZE)
                .width(Fill)
                .on_toggle(move |on| Message::Tick(category, on)),
            text(draft.of(category).count()).size(TEXT_SIZE).width(50),
            pick_list(kinds.clone(), current, move |kind| Message::Kind(
                category, kind
            ))
            .text_size(TEXT_SIZE)
            .padding([3, 8])
            .width(190),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    });
    let heading = |says| text(says).size(TEXT_SIZE).style(text::secondary);
    let count = draft.wanted().count();
    let scope = |label, of| {
        radio(label, of, Some(draft.only_selected), Message::OnlySelected)
            .size(14)
            .text_size(TEXT_SIZE)
    };
    let scopes = draft.all.iter().any(|one| one.is_selected).then(|| {
        row![
            scope("Only what is selected", true),
            scope("Everything in this view", false)
        ]
        .spacing(20)
    });
    let can = count > 0 && (!draft.leader || draft.reach().is_some());
    let length = draft.leader.then(|| {
        row![
            text("mm long on paper").size(TEXT_SIZE),
            text_input("10", &draft.length)
                .id("Leader length")
                .size(TEXT_SIZE)
                .padding([3, 8])
                .width(60)
                .on_input(Message::Length),
        ]
        .spacing(8)
        .align_y(Center)
    });
    column![dialog::title(
        "Tag All",
        Some(Message::Cancel),
        Some(Message::Help)
    )]
    .push(scopes)
    .push(
        row![
            heading("What to tag").width(Fill),
            heading("Not yet").width(50),
            heading("Type of tag").width(190),
        ]
        .spacing(8),
    )
    .push(scrollable(column(rows).spacing(6).width(Fill)).height(Fill))
    .push(
        draft
            .wanted()
            .any(|(one, _)| is_long(one.category))
            .then(|| {
                checkbox(draft.along)
                    .label("Turn those of walls, beams, ducts and pipes to run along them")
                    .size(14)
                    .text_size(TEXT_SIZE)
                    .on_toggle(Message::Along)
            }),
    )
    .push(
        row![
            checkbox(draft.leader)
                .label("A line to each")
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(Message::Leader),
        ]
        .push(length)
        .spacing(12)
        .align_y(Center),
    )
    .push(
        checkbox(draft.apart)
            .label("Keep them off each other and off other writing")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(Message::Apart),
    )
    .push(
        row![
            text(match count {
                1 => "1 tag".to_string(),
                count => format!("{count} tags"),
            })
            .size(TEXT_SIZE)
            .style(text::secondary),
            space().width(Fill),
            cancel("Cancel", Message::Cancel),
            dialog::main("Add tags", can.then_some(Message::Done)),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .spacing(10)
    .into()
}
