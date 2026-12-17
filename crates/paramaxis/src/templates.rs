//! The dialog for view templates: what each of them says, and which the view
//! being worked in follows. Changes apply at once.

use iced::widget::{
    button, checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{
    Category, DetailLevel, Document, ElementId, PhaseFilter, Setting, Side, Upright, ViewSettings,
    VisualStyle,
};

use crate::app::App;
use crate::dialog::{action, main, title};
use crate::dock::Panel;
use crate::properties::{SCALES, Scale};
use crate::viewing::{Named, is_view, side_of};
use crate::visibility::{Target, Visibility};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// The view being worked in.
    view: Option<Panel>,
    chosen: Option<ElementId>,
    name: Option<String>,
    /// The cut height as it is being typed, in millimetres.
    cut: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Choose(ElementId),
    /// Has the view follow one, or none.
    Follow(Option<ElementId>),
    /// Sets the view up like the chosen one, once.
    Copy,
    /// Makes one from how the view is set up, which follows it from then on.
    New,
    Duplicate,
    Delete,
    Name(String),
    Named,
    /// The cut height of plans, as it is typed.
    Cut(String),
    Scale(u32),
    Detail(Option<DetailLevel>),
    Style(VisualStyle),
    Phases(PhaseFilter),
    Shadows(bool),
    Show(Category, bool),
    /// Whether it says something, or leaves that to each view.
    Include(Setting, bool),
    /// Opens the categories and filters of one for plans.
    Categories,
    Close,
}

impl App {
    pub fn open_templates(&mut self) {
        let view = self.active_view().filter(|p| is_view(*p));
        let chosen = view.and_then(|v| self.template_on(v));
        self.review.templates = Draft {
            view,
            chosen: chosen.or(self.doc.templates().first().copied()),
            name: None,
            cut: None,
        };
    }

    /// The template that a view of any kind follows.
    pub fn template_on(&self, view: Panel) -> Option<ElementId> {
        followed(&self.doc, view)
    }

    fn follow(&mut self, view: Panel, template: Option<ElementId>) {
        if let Panel::Plan(plan) = view {
            self.change("View Template", |t| t.set_view_template(plan, template));
        } else if let Some(side) = self.side_of(view) {
            self.change("View Template", |t| t.set_upright_template(side, template));
        }
    }

    /// Makes a template from how a view is set up, and has it follow that.
    pub fn save_template(&mut self, view: Panel) {
        let name = format!("{} template", view.title(&self.doc));
        let name = self.free_name(&name, &self.doc.templates());
        let side = self.side_of(view);
        let mut made = None;
        self.change("View Template", |t| {
            let id = match (view, side) {
                (Panel::Plan(plan), _) => {
                    let id = t.create_template(&name, plan)?;
                    t.set_view_template(plan, Some(id))?;
                    id
                }
                (_, side) => {
                    let side = side.flatten();
                    let id = t.create_upright_template(&name, side)?;
                    t.set_upright_template(side, Some(id))?;
                    id
                }
            };
            made = Some(id);
            Ok(())
        });
        self.review.templates.chosen = made.or(self.review.templates.chosen);
    }

    fn keep_template_name(&mut self) {
        let draft = &mut self.review.templates;
        if let (Some(name), Some(id)) = (draft.name.take(), draft.chosen)
            && self.doc.name(id).is_ok_and(|now| now != name)
        {
            self.change("Rename Template", |t| t.rename(id, &name));
        }
    }

    /// Takes the cut height that was typed: none for as usual, or so many
    /// millimetres above the level.
    fn keep_cut_height(&mut self) {
        let draft = &mut self.review.templates;
        let (Some(typed), Some(id)) = (draft.cut.take(), draft.chosen) else {
            return;
        };
        let typed = typed.trim().trim_end_matches("mm").trim();
        let height = match typed {
            "" => None,
            typed => match typed.parse::<f64>() {
                Ok(h) if h.is_finite() && h > 0.0 => Some(h),
                _ => {
                    let why = "The cut height is a number of millimetres above the level.";
                    self.notice = Some(why.into());
                    return;
                }
            },
        };
        self.edit_template(id, |s| s.cut_height = height);
    }

    /// Opens the dialog for what a view shows, or for its template if that says.
    pub fn open_visibility(&mut self, view: Panel) {
        let template = self.template_on(view);
        let template = template.filter(|t| self.doc.governs(Some(*t), Setting::Visibility));
        let target = match (template, view) {
            (Some(template), _) => Target::Named(template),
            (None, Panel::Plan(plan)) => Target::Named(plan),
            (None, _) => match side_of(view) {
                Some(side) => Target::Upright(side),
                None => return,
            },
        };
        self.review.page = None;
        self.visibility = Some(Visibility::new(target));
    }

    /// Changes what a template says.
    pub fn edit_template(&mut self, id: ElementId, edit: impl FnOnce(&mut ViewSettings)) {
        if let Ok(template) = self.doc.template(id) {
            let mut settings = template.settings.clone();
            edit(&mut settings);
            self.change("View Template", |t| t.set_view_settings(id, settings));
        }
    }

    pub fn update_templates(&mut self, message: Message) {
        use Message as M;
        self.notice = None;
        if let M::Name(name) = message {
            self.review.templates.name = Some(name);
            return;
        }
        if let M::Cut(typed) = message {
            self.review.templates.cut = Some(typed);
            return;
        }
        self.keep_template_name();
        self.keep_cut_height();
        let Draft { view, chosen, .. } = self.review.templates;
        match (message, view, chosen) {
            (M::Choose(id), ..) => self.review.templates.chosen = Some(id),
            (M::Close, ..) => self.review.page = None,
            (M::Follow(to), Some(view), _) => {
                self.follow(view, to);
                self.review.templates.chosen = to.or(chosen);
            }
            (M::New, Some(view), _) => self.save_template(view),
            (M::Copy, Some(view), Some(id)) => self.copy_template(view, id),
            (M::Duplicate, _, Some(id)) => {
                let name = self.doc.name(id).unwrap_or_default().to_string();
                let name = self.free_name(&name, &self.doc.templates());
                let mut made = None;
                self.change("Duplicate Template", |t| {
                    made = Some(t.duplicate_template(id, &name)?);
                    Ok(())
                });
                self.review.templates.chosen = made.or(chosen);
            }
            (M::Delete, _, Some(id)) => {
                self.change("Delete Template", |t| t.delete(id));
                self.review.templates.chosen = self.doc.templates().first().copied();
            }
            (M::Scale(scale), _, Some(id)) => self.edit_template(id, |s| s.scale = scale),
            (M::Detail(detail), _, Some(id)) => self.edit_template(id, |s| s.detail = detail),
            (M::Style(style), _, Some(id)) => self.edit_template(id, |s| s.style = style),
            (M::Phases(filter), _, Some(id)) => self.edit_template(id, |s| s.phase_filter = filter),
            (M::Shadows(on), _, Some(id)) => self.edit_template(id, |s| s.shadows = on),
            (M::Show(category, on), _, Some(id)) => self.edit_template(id, |s| {
                match on {
                    true => s.hidden.remove(&category),
                    false => s.hidden.insert(category),
                };
            }),
            (M::Include(setting, on), _, Some(id)) => {
                if let Ok(template) = self.doc.template(id) {
                    let mut free = template.free.clone();
                    match on {
                        true => free.remove(&setting),
                        false => free.insert(setting),
                    };
                    self.change("View Template", |t| t.set_template_free(id, free));
                }
            }
            (M::Categories, _, Some(id)) => {
                self.review.page = None;
                self.visibility = Some(Visibility::new(Target::Named(id)));
            }
            _ => {}
        }
    }

    /// Sets a view up like a template, without it following that.
    fn copy_template(&mut self, view: Panel, id: ElementId) {
        let Ok(template) = self.doc.template(id).cloned() else {
            return;
        };
        if let Panel::Plan(plan) = view {
            self.change("Apply Template", |t| {
                // What either template leaves to it stays as it is.
                let now = t.view_settings(plan)?.into_owned();
                let settings = template.over(&now);
                t.set_view_template(plan, None)?;
                t.set_view_settings(plan, settings)
            });
        } else if let Some(side) = self.side_of(view) {
            self.change("Apply Template", |t| {
                t.set_upright(Upright {
                    template: None,
                    ..t.upright(side).following(&template)
                })?;
                match side {
                    Some(on @ (Side::Facing(_) | Side::Section(_)))
                        if template.governs(Setting::Scale) =>
                    {
                        t.set_side_scale(on, template.settings.scale)
                    }
                    _ => Ok(()),
                }
            });
        }
        if self.notice.is_none() {
            let view = view.title(&self.doc);
            self.notice = Some(format!(
                "{view} is set up like it now, and can be changed by itself."
            ));
        }
    }
}

fn followed(doc: &Document, view: Panel) -> Option<ElementId> {
    match view {
        Panel::Plan(plan) => doc.template_of(plan),
        _ => doc.upright(side_of(view)?).template,
    }
}

/// A list of templates for a view to follow, or none of them.
pub fn choices(doc: &Document, upright: bool) -> Vec<Named<Option<ElementId>>> {
    let all = doc.templates_for(upright).into_iter();
    let all = all.map(|id| Named(Some(id), doc.name(id).unwrap_or_default().into()));
    let none = Named(None, "(its own settings)".into());
    std::iter::once(none).chain(all).collect()
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let small = |words: String| text(words).size(TEXT_SIZE);
    let faint = |words: &'a str| text(words).size(TEXT_SIZE).style(text::secondary);
    let chosen = draft
        .chosen
        .and_then(|id| Some((id, doc.template(id).ok()?)));
    let here = draft.view.map(|view| {
        let follows = followed(doc, view);
        let all = choices(doc, !matches!(view, Panel::Plan(_)));
        let current = all.iter().find(|c| c.0 == follows).cloned();
        row![
            small(format!("{} follows", view.title(doc))),
            pick_list(all, current, |c| Message::Follow(c.0))
                .text_size(TEXT_SIZE)
                .padding([2, 6])
                .width(210),
            space().width(Fill),
            action("New from this view", Some(Message::New)),
        ]
        .spacing(8)
        .align_y(Center)
    });

    let mut list = column![].spacing(2);
    for (heading, upright) in [
        ("For plans", false),
        ("For elevations, sections and 3D", true),
    ] {
        let all = doc.templates_for(upright);
        if all.is_empty() {
            continue;
        }
        list = list.push(container(faint(heading)).padding([4, 0]));
        for id in all {
            let style = match draft.chosen == Some(id) {
                true => button::primary,
                false => button::text,
            };
            let name = text(doc.name(id).unwrap_or_default()).size(TEXT_SIZE);
            list = list.push(
                button(name)
                    .width(Fill)
                    .padding([3, 8])
                    .style(style)
                    .on_press(Message::Choose(id)),
            );
        }
    }
    let details: Element<'a, Message> = match chosen {
        Some((id, template)) => {
            let fits = draft
                .view
                .is_some_and(|v| matches!(v, Panel::Plan(_)) != template.upright);
            said(doc, draft, id, template, fits)
        }
        None => faint(
            "There are none yet. One says how views are shown, so that several look alike and \
             are changed together.",
        )
        .into(),
    };
    column![title(
        "View Templates",
        Some(Message::Close),
        Some(Message::Help)
    )]
    .push(here)
    .push(rule::horizontal(1))
    .push(
        row![
            scrollable(list).width(FillPortion(2)).height(Fill),
            rule::vertical(1),
            container(details).width(FillPortion(3)).height(Fill),
        ]
        .spacing(12)
        .height(Fill),
    )
    .push(row![
        space().width(Fill),
        main("Done", Some(Message::Close))
    ])
    .spacing(10)
    .into()
}

/// What one template says.
fn said<'a>(
    doc: &'a Document,
    draft: &'a Draft,
    id: ElementId,
    template: &'a paramaxis_core::ViewTemplate,
    fits: bool,
) -> Element<'a, Message> {
    let settings = &template.settings;
    let field = |label: &'a str, setting, input: Element<'a, Message>| {
        let include = checkbox(template.governs(setting))
            .label(label)
            .size(14)
            .text_size(TEXT_SIZE)
            .width(106)
            .on_toggle(move |on| Message::Include(setting, on));
        row![include, input].spacing(6).align_y(Center)
    };
    let name = draft.name.as_deref().unwrap_or(&template.name);
    let name = text_input("", name)
        .id("Template Name")
        .size(TEXT_SIZE)
        .padding([3, 6])
        .on_input(Message::Name)
        .on_submit(Message::Named);
    let used = match doc.followers(id) {
        0 => "No views follow it.".to_string(),
        1 => "1 view follows it.".to_string(),
        n => format!("{n} views follow it."),
    };
    let scales = {
        let current = Scale(settings.scale);
        let scales = pick_list(SCALES.map(Scale), Some(current), |s| Message::Scale(s.0));
        field("Scale", Setting::Scale, picker(scales))
    };
    // Views with no scale show everything unless told otherwise.
    let mut levels: Vec<_> = DetailLevel::ALL
        .map(|d| Named(Some(d), d.name().to_string()))
        .into();
    if !template.upright {
        levels.insert(0, Named(None, "By scale".into()));
    }
    let detail = match template.upright {
        true => settings.detail.or(Some(DetailLevel::Fine)),
        false => settings.detail,
    };
    let current = levels.iter().find(|d| d.0 == detail).cloned();
    let levels = pick_list(levels, current, |d| Message::Detail(d.0));
    let styles = VisualStyle::ALL.map(|s| Named(s, s.name().into()));
    let current = Named(settings.style, settings.style.name().into());
    let styles = pick_list(styles, Some(current), |s| Message::Style(s.0));
    let phases = {
        let all = PhaseFilter::ALL.map(|f| Named(f, f.name().to_string()));
        let current = Named(settings.phase_filter, settings.phase_filter.name().into());
        let phases = pick_list(all, Some(current), |f| Message::Phases(f.0));
        field("Phase filter", Setting::PhaseFilter, picker(phases))
    };
    let cut = (!template.upright).then(|| {
        let height = settings
            .cut_height
            .map(|h| crate::properties::number(h, ""));
        let height = draft.cut.clone().or(height).unwrap_or_default();
        let input = text_input("As usual", &height)
            .id("Template Cut Height")
            .size(TEXT_SIZE)
            .padding([3, 6])
            .on_input(Message::Cut)
            .on_submit(Message::Named);
        let input = row![input, text("mm").size(TEXT_SIZE)]
            .spacing(4)
            .align_y(Center);
        field("Cut height", Setting::CutHeight, input.into())
    });
    let shadows = checkbox(settings.shadows)
        .label("On")
        .size(14)
        .text_size(TEXT_SIZE)
        .on_toggle(Message::Shadows);
    let shown: Element<'a, Message> = match template.upright {
        false => field(
            "Categories",
            Setting::Visibility,
            action("Categories and filters…", Some(Message::Categories)),
        )
        .into(),
        true => {
            let all = crate::review::upright_categories(doc, &settings.hidden);
            let all = all.into_iter().map(|c| {
                checkbox(!settings.hidden.contains(&c))
                    .label(c.name())
                    .size(14)
                    .text_size(TEXT_SIZE)
                    .on_toggle(move |on| Message::Show(c, on))
                    .into()
            });
            let what = text("Those ticked are shown:").size(TEXT_SIZE);
            let heading = field("Categories", Setting::Visibility, what.into());
            let more = action("Colours and filters…", Some(Message::Categories));
            column![heading, column(all).spacing(6), more]
                .spacing(6)
                .into()
        }
    };
    let rows = column![
        name,
        text(used).size(TEXT_SIZE).style(text::secondary),
        row![
            action("Copy to this view once", fits.then_some(Message::Copy)),
            action("Duplicate", Some(Message::Duplicate)),
            action("Delete", Some(Message::Delete)),
        ]
        .spacing(4),
        text("Settings not ticked are left to each view.")
            .size(TEXT_SIZE)
            .style(text::secondary),
    ]
    .push(scales)
    .push(field("Detail", Setting::Detail, picker(levels)))
    .push(field("Visual style", Setting::Style, picker(styles)))
    .push(phases)
    .push(cut)
    .push(field("Shadows", Setting::Shadows, shadows.into()))
    .push(shown)
    .spacing(8)
    .padding([0, 14]);
    scrollable(rows).height(Fill).into()
}

fn picker<'a, T, L, V>(list: pick_list::PickList<'a, T, L, V, Message>) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
    L: std::borrow::Borrow<[T]> + 'a,
    V: std::borrow::Borrow<T> + 'a,
{
    list.text_size(TEXT_SIZE).padding([2, 6]).width(170).into()
}
