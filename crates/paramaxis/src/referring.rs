//! Finds every view that something is in, and the sheets those are on.

use std::collections::BTreeSet;

use iced::widget::{button, column, row, scrollable, space, text};
use iced::{Center, Element, Fill, Theme};
use paramaxis_core::{BuildingModel, Document, ElementId, Facing, Placed, Point2, ScheduleRow};

use paramaxis_view::Scene;

use crate::app::{App, Command, model_in};
use crate::dialog::{main, title};
use crate::dock::Panel;
use crate::elevation::{Elevation, Source};
use crate::plan::Plan;

const TEXT_SIZE: f32 = 12.0;

/// A view that has the thing in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub panel: Panel,
    title: String,
    /// The sheets that the view is on.
    sheets: Vec<ElementId>,
}

/// What was looked for, and where it was found.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    of: Option<ElementId>,
    name: String,
    pub places: Vec<Place>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Open(Panel),
    Close,
}

/// The tab that shows what is on a sheet, if it has one.
fn panel_of(placed: Placed) -> Option<Panel> {
    Some(match placed {
        Placed::Plan(id) => Panel::Plan(id),
        Placed::Elevation(facing) => Panel::Elevation(Source::Facing(facing)),
        Placed::Section(id) => Panel::Elevation(Source::Section(id)),
        Placed::Schedule(id) => Panel::Schedule(id),
        Placed::Model => Panel::View,
        Placed::Saved(id) => Panel::Saved(id),
        Placed::Keynotes => return None,
    })
}

/// The sheets that a view is on.
pub fn sheets_with(doc: &Document, panel: Panel) -> Vec<ElementId> {
    let sheets = doc.sheets().into_iter();
    let has = |id: &ElementId| {
        let sheet = doc.sheet(*id).ok();
        let mut views = sheet.into_iter().flat_map(|s| &s.viewports);
        views.any(|v| panel_of(v.view) == Some(panel))
    };
    sheets.filter(has).collect()
}

/// Whether two stretches have any of each other.
fn meet((a, b): (f64, f64), (c, d): (f64, f64)) -> bool {
    a <= d && c <= b
}

impl App {
    /// Whether some of a thing is inside a box in plan.
    fn is_inside(&self, id: ElementId, [low, high]: [Point2; 2]) -> bool {
        let built = self.scene.extent(Some(&[id].into()), 0.0);
        let found = built.map(|b| [(b.low[0], b.high[0]), (b.low[1], b.high[1])]);
        let found = found.or_else(|| {
            let places = self.doc.plan_extent(id);
            let along = |pick: fn(&Point2) -> f64| {
                let all = places.iter().map(pick);
                let range = (f64::INFINITY, f64::NEG_INFINITY);
                all.fold(range, |(a, b), v| (a.min(v), b.max(v)))
            };
            (!places.is_empty()).then(|| [along(|p| p.x), along(|p| p.y)])
        });
        // What has no place of its own is wherever the plan is.
        found.is_none_or(|[x, y]| meet(x, (low.x, high.x)) && meet(y, (low.y, high.y)))
    }

    fn is_on_plan(&self, id: ElementId, view: ElementId) -> bool {
        let moment = self.doc.moment_of(view);
        let other = moment.filter(|m| !self.moments.contains_key(m));
        let other = other.map(|m| BuildingModel::at(&self.doc, Some(m)));
        let model = other
            .as_ref()
            .unwrap_or_else(|| model_in(&self.doc, &self.model, &self.moments, view));
        let plan = Plan::new(&self.doc, model, view);
        plan.is_some_and(|plan| {
            plan.shows(id) && plan.crop.is_none_or(|crop| self.is_inside(id, crop))
        })
    }

    /// Whether the crop of an elevation or section takes in any of something.
    fn is_in_frame(&self, on: &Elevation, scene: &Scene, one: &BTreeSet<ElementId>) -> bool {
        let Some([low, high]) = on.frame else {
            return true;
        };
        let across = |x, y| on.plane().across(Point2::new(x, y));
        let from = across(0.0, 0.0);
        let turn = (across(0.0, 1.0) - from).atan2(across(1.0, 0.0) - from);
        scene.extent(Some(one), turn).is_some_and(|b| {
            meet((b.low[0] + from, b.high[0] + from), (low.x, high.x))
                && meet((b.low[2], b.high[2]), (low.y, high.y))
        })
    }

    fn is_on_upright(&self, id: ElementId, panel: Panel) -> bool {
        let shown = self.without(panel);
        let (model, scene) = match &shown {
            Some((model, scene)) => (model, scene),
            None => (&self.model, &self.scene),
        };
        let one: BTreeSet<_> = [id].into();
        let Panel::Elevation(source) = panel else {
            let side = self.side_of(panel).flatten();
            let within = self.doc.upright(side).cut_to();
            let turn = within.map_or(0.0, |b| b.turn);
            // Cut off at the edge, from where it looks now or would if opened.
            if let Some(crop) = self.doc.upright(side).cropped_to()
                && let Some(view) = crate::views_3d::view_of(panel)
            {
                let open = self
                    .open_3d(view)
                    .map(|(view, _)| (view.camera, &view.scene));
                let saved = self.doc.upright(side).saved;
                let saved = saved.map(|from| (crate::walk::camera_at(scene, &from), scene));
                if let Some((camera, scene)) = open.or(saved)
                    && !crate::cropping::could_see(&camera, scene, &crop, id)
                {
                    return false;
                }
            }
            return scene.extent(Some(&one), turn).is_some_and(|found| {
                within.is_none_or(|b| {
                    let axis = |i: usize| ((found.low[i], found.high[i]), (b.low[i], b.high[i]));
                    (0..3).map(axis).all(|(a, b)| meet(a, b))
                })
            });
        };
        if let Some(elevation) = Elevation::new(&self.doc, model, source, None)
            && let found = elevation.names(id)
            && (found || !self.is_in_frame(&elevation, scene, &one))
        {
            return found;
        }
        let whole = source.side().map(|side| self.doc.whole_side(side));
        let Some(paramaxis_core::Side::Section(section)) = whole else {
            return scene.extent(Some(&one), 0.0).is_some();
        };
        let Ok((line, depth)) = self.doc.section_cut(section) else {
            return false;
        };
        let steps = self.doc.section_steps(section).unwrap_or_default();
        let nearest = steps.iter().map(|s| s.beyond).fold(0.0, f64::min);
        let (x, y) = line.direction_at(0.0);
        let from = line.start;
        scene.extent(Some(&one), y.atan2(x)).is_some_and(|b| {
            let along = x * from.x + y * from.y;
            let beyond = x * from.y - y * from.x;
            meet((b.low[0], b.high[0]), (along, along + line.length()))
                && meet((b.low[1], b.high[1]), (beyond + nearest, beyond + depth))
        })
    }

    /// Every view that has a thing in it, whether or not it is open.
    pub fn views_with(&self, id: ElementId) -> Vec<Place> {
        let plans = self.doc.views().into_iter().map(|(view, _)| view);
        let plans = plans.filter(|view| self.is_on_plan(id, *view));
        let mut panels: Vec<_> = plans.map(Panel::Plan).collect();
        let facing = Facing::ALL.map(Source::Facing).into_iter();
        let sections = self.doc.sections().into_iter().map(Source::Section);
        let upright = facing.chain(sections).map(Panel::Elevation);
        let named = self.doc.named_views().into_iter().map(Panel::Saved);
        let upright = upright.chain([Panel::View]).chain(named);
        panels.extend(upright.filter(|panel| self.is_on_upright(id, *panel)));
        let schedules = self.doc.schedules().into_iter().filter(|schedule| {
            let model = self.doc.model_listed(*schedule, &self.model);
            let rows = self.doc.schedule_rows(*schedule, &model);
            let mut rows = rows.into_iter().flatten();
            rows.any(|r| matches!(r, ScheduleRow::Elements(ids) if ids.contains(&id)))
        });
        panels.extend(schedules.map(Panel::Schedule));
        let place = |panel: Panel| Place {
            panel,
            title: match panel {
                Panel::Schedule(_) => format!("Schedule: {}", panel.title(&self.doc)),
                _ => panel.title(&self.doc),
            },
            sheets: sheets_with(&self.doc, panel),
        };
        panels.into_iter().map(place).collect()
    }

    /// Looks for what is selected, as the dialog opens.
    pub fn find_referring(&mut self) {
        let one = self.view.selected.first().copied();
        let one = one.filter(|_| self.view.selected.len() == 1);
        self.review.referring = Draft {
            of: one,
            name: one.map_or(String::new(), |id| {
                let kind = self.doc.type_of(id).and_then(|kind| self.doc.name(kind));
                let category = self.doc.category(id).map_or("", |c| c.name());
                format!("{category}: {}", kind.unwrap_or_default())
            }),
            places: one.map_or(vec![], |id| self.views_with(id)),
        };
    }

    pub fn update_referring(&mut self, message: Message) {
        match message {
            Message::Help => {}
            Message::Close => self.review.page = None,
            Message::Open(panel) => {
                self.review.page = None;
                let Some(id) = self.review.referring.of else {
                    return;
                };
                self.run(Command::Select);
                self.open_view(panel);
                self.select(Some(id));
                self.put_in_middle(panel, id);
            }
        }
    }

    pub fn open_view(&mut self, panel: Panel) {
        match crate::views_3d::view_of(panel) {
            Some(view) => self.show_3d(view),
            None => self.dock.open(panel),
        }
        if crate::viewing::is_view(panel) {
            self.last_view = Some(panel);
        }
        self.sync_views();
    }

    /// Brings a thing to the middle of a flat view.
    fn put_in_middle(&mut self, panel: Panel, id: ElementId) {
        let built = self.scene.extent(Some(&[id].into()), 0.0);
        let middle = built.map(|b| [0, 1, 2].map(|i| (b.low[i] + b.high[i]) / 2.0));
        let place = match (panel, middle) {
            (Panel::Plan(_), Some([x, y, _])) => Some(Point2::new(x, y)),
            (Panel::Plan(_), None) => {
                let places = self.doc.plan_extent(id);
                let count = places.len() as f64;
                let sum = |pick: fn(&Point2) -> f64| places.iter().map(pick).sum::<f64>() / count;
                (!places.is_empty()).then(|| Point2::new(sum(|p| p.x), sum(|p| p.y)))
            }
            (Panel::Elevation(source), Some([x, y, z])) => {
                let shown = self.elevations.get(&source);
                shown.map(|e| Point2::new(e.plane().across(Point2::new(x, y)), z))
            }
            _ => None,
        };
        if let Some(place) = place {
            self.centre_on(panel, place);
        }
    }

    /// Opens the sheet that a view is on.
    pub fn open_sheet_of(&mut self, panel: Panel) {
        if let Some(sheet) = sheets_with(&self.doc, panel).first() {
            self.dock.open(Panel::Sheet(*sheet));
            self.active_sheet = Some(*sheet);
            self.sync_views();
        }
    }
}

pub fn view<'a>(doc: &Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |words: String| text(words).size(TEXT_SIZE).style(text::secondary);
    let says = match (draft.of, draft.places.len()) {
        (None, _) => "Select one thing first, to see which views it is in.".into(),
        (_, 0) => format!("{} is in no view.", draft.name),
        (_, 1) => format!("{} is in 1 view. Click it to go there.", draft.name),
        (_, n) => format!("{} is in {n} views. Click one to go there.", draft.name),
    };
    let rows = draft.places.iter().map(|place| {
        let numbers = place.sheets.iter().filter_map(|id| doc.sheet(*id).ok());
        let numbers: Vec<_> = numbers.map(|s| s.number.clone()).collect();
        let sheets = match numbers.is_empty() {
            true => String::new(),
            false => format!("on {}", numbers.join(", ")),
        };
        button(
            row![
                text(&place.title).size(TEXT_SIZE).width(Fill),
                faint(sheets)
            ]
            .spacing(12),
        )
        .padding([5, 8])
        .width(Fill)
        .style(|theme: &Theme, status| {
            let palette = theme.extended_palette();
            let lit = status == button::Status::Hovered;
            button::Style {
                background: lit.then(|| palette.background.weak.color.into()),
                text_color: palette.background.base.text,
                ..Default::default()
            }
        })
        .on_press(Message::Open(place.panel))
        .into()
    });
    column![
        title("Referring Views", Some(Message::Close), Some(Message::Help)),
        faint(says),
        scrollable(column(rows).width(Fill)).height(Fill),
        row![
            faint("In an elevation or a 3D view, something else may be in front of it.".into()),
            space().width(Fill),
            main("Done", Some(Message::Close)),
        ]
        .align_y(Center),
    ]
    .spacing(12)
    .into()
}
