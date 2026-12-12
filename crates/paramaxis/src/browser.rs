//! Project Browser: opens views and palettes.

use std::collections::BTreeSet;
use std::fmt;

use iced::widget::{button, column, container, pick_list, scrollable, text};
use iced::{Element, Fill, Theme, padding};
use paramaxis_core::{Category, CategoryKind, Document, ElementId, ViewKind};

use paramaxis_tools::Facing;

use crate::dock::{Dock, Panel};
use crate::elevation::Source;

#[derive(Debug, Clone)]
pub enum Message {
    Open(Panel),
    NewSchedule(Category),
    NewAreaPlan(AreaPlan),
    NewSheet,
    /// Folds or unfolds the group under a heading.
    Fold(&'static str),
}

/// Headings of the groups that are folded away.
pub type Folded = BTreeSet<&'static str>;

/// An area plan that could be made.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaPlan {
    pub level: ElementId,
    pub scheme: ElementId,
    name: String,
}

impl fmt::Display for AreaPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// Every level and scheme that has no area plan yet.
fn area_plans(doc: &Document, views: &[(ElementId, ViewKind)]) -> Vec<AreaPlan> {
    let name = |id| doc.name(id).unwrap_or_default();
    // Each of these looks through the whole project, so only once.
    let all_levels = doc.levels();
    let schemes = doc.area_schemes().into_iter();
    let plans = schemes.flat_map(|scheme| {
        let levels = all_levels.clone().into_iter();
        levels.map(move |level| AreaPlan {
            level,
            scheme,
            name: format!("{}: {}", name(scheme), name(level)),
        })
    });
    plans
        .filter(|p| {
            let (level, scheme) = (p.level, p.scheme);
            let kind = ViewKind::AreaPlan { level, scheme };
            !views.iter().any(|(_, k)| *k == kind)
        })
        .collect()
}

/// A category that can be scheduled.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scheduled(Category);

impl fmt::Display for Scheduled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.name())
    }
}

fn scheduled() -> Vec<Scheduled> {
    let categories = Category::ALL.iter().filter(|c| {
        (c.kind() == CategoryKind::Model
            && !matches!(c, Category::RoomSeparation | Category::AreaBoundaries))
            || matches!(c, Category::Levels | Category::Grids)
    });
    let mut categories: Vec<_> = categories.copied().map(Scheduled).collect();
    categories.sort_by_key(|c| c.0.name());
    categories
}

pub fn view<'a>(doc: &'a Document, dock: &Dock, folded: &Folded) -> Element<'a, Message> {
    let item = |label: String, panel| {
        let visible = dock.is_visible(panel);
        button(text(label).size(12))
            .padding([2, 8])
            .width(Fill)
            .style(move |theme: &Theme, status| {
                let palette = theme.extended_palette();
                let hovered = status == button::Status::Hovered;
                button::Style {
                    background: hovered.then(|| palette.background.weak.color.into()),
                    text_color: if visible {
                        palette.primary.base.color
                    } else {
                        palette.background.base.text
                    },
                    ..Default::default()
                }
            })
            .on_press(Message::Open(panel))
            .into()
    };
    let all_views = doc.views();
    let plans = |shown: fn(ViewKind) -> bool| {
        let views = all_views.iter().copied();
        let views = views.filter(move |(_, kind)| shown(*kind));
        let items = views.map(|(id, kind)| {
            let name = doc.name(id).unwrap_or_default();
            let name = match kind.scheme() {
                Some(scheme) => format!("{}: {name}", doc.name(scheme).unwrap_or_default()),
                None => name.to_string(),
            };
            item(name, Panel::Plan(id))
        });
        items.collect::<Vec<_>>()
    };
    let new_area_plan = pick_list(
        area_plans(doc, &all_views),
        None::<AreaPlan>,
        Message::NewAreaPlan,
    )
    .placeholder("New area plan…")
    .text_size(12)
    .padding([2, 8])
    .width(Fill);
    let elevations = Facing::ALL.map(|facing| {
        let panel = Panel::Elevation(Source::Facing(facing));
        item(facing.name().to_string(), panel)
    });
    let sections = doc.sections().into_iter().map(|id| {
        let name = doc.name(id).unwrap_or_default();
        item(name.to_string(), Panel::Elevation(Source::Section(id)))
    });
    let schedules = doc.schedules().into_iter().map(|id| {
        let name = doc.name(id).unwrap_or_default();
        item(name.to_string(), Panel::Schedule(id))
    });
    let new_schedule = pick_list(scheduled(), None::<Scheduled>, |c| {
        Message::NewSchedule(c.0)
    })
    .placeholder("New schedule…")
    .text_size(12)
    .padding([2, 8])
    .width(Fill);
    let others = [Panel::Properties, Panel::History].map(|panel| item(panel.title(doc), panel));
    let group = |label: &'static str, contents: Vec<Element<'a, Message>>| {
        let open = !folded.contains(label);
        let mark = if open { "▾" } else { "▸" };
        let heading = button(text(format!("{mark} {label}")).size(12))
            .padding([2, 0])
            .width(Fill)
            .style(|theme: &Theme, status| {
                let mut style = button::text(theme, status);
                style.text_color = style.text_color.scale_alpha(0.6);
                style
            })
            .on_press(Message::Fold(label));
        column![heading].push(open.then(|| column(contents).padding(padding::left(8))))
    };
    let mut area = plans(|k| k.scheme().is_some());
    area.push(container(new_area_plan).into());
    let families = doc.loaded_families().into_iter().map(|(id, category)| {
        let name = doc.name(id).unwrap_or_default();
        item(format!("{}: {name}", category.name()), Panel::Family(id))
    });
    let sheets = doc.sheets().into_iter();
    let mut sheets: Vec<_> = sheets
        .map(|id| item(Panel::Sheet(id).title(doc), Panel::Sheet(id)))
        .collect();
    let new_sheet = button(text("New sheet").size(12))
        .padding([2, 8])
        .style(button::subtle)
        .on_press(Message::NewSheet);
    sheets.push(new_sheet.into());
    let mut tables: Vec<_> = schedules.collect();
    tables.push(container(new_schedule).into());
    scrollable(
        column![
            group(
                "Floor Plans",
                plans(|k| matches!(k, ViewKind::FloorPlan { .. }))
            ),
            group("Ceiling Plans", plans(ViewKind::is_ceiling)),
            group("Area Plans", area),
            group("Elevations", elevations.into_iter().collect()),
            group("Sections", sections.collect()),
            group("3D Views", vec![item(Panel::View.title(doc), Panel::View)]),
            group("Schedules", tables),
            group("Sheets", sheets),
            group("Families", families.collect()),
            group("Palettes", others.into_iter().collect()),
        ]
        .spacing(2)
        .padding(8),
    )
    .width(Fill)
    .height(Fill)
    .into()
}
