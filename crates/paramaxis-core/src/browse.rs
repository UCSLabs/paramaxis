//! Ways to sort views, sheets and schedules into folders.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::transaction::check_name;
use crate::{Document, ElementId, Error, Placed, Result, Side, ViewKind};

/// The parts of a project that are sorted each in their own way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shelf {
    Views,
    Sheets,
    Schedules,
}

impl Shelf {
    pub const ALL: [Self; 3] = [Self::Views, Self::Sheets, Self::Schedules];

    pub fn name(self) -> &'static str {
        match self {
            Self::Views => "Views",
            Self::Sheets => "Sheets",
            Self::Schedules => "Schedules",
        }
    }

    /// What its contents can be sorted by.
    pub fn facts(self) -> &'static [Fact] {
        use Fact as F;
        match self {
            Self::Views => &[
                F::Name,
                F::Kind,
                F::Level,
                F::Scale,
                F::Detail,
                F::Phase,
                F::Template,
                F::Sheet,
            ],
            Self::Sheets => &[
                F::Name,
                F::Number,
                F::Paper,
                F::DrawnBy,
                F::CheckedBy,
                F::Date,
            ],
            Self::Schedules => &[F::Name, F::Category, F::Sheet],
        }
    }
}

/// Something said about a view, sheet or schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fact {
    Name,
    Kind,
    Level,
    Scale,
    Detail,
    Phase,
    Template,
    /// The number of the sheet that it is on.
    Sheet,
    Number,
    Paper,
    DrawnBy,
    CheckedBy,
    Date,
    Category,
    /// One of the project's parameters.
    Own(ElementId),
}

impl Fact {
    /// What it is called. One of the project's parameters has a name of its own,
    /// which [`Document::facts_for`] gives.
    pub fn name(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Kind => "Type of view",
            Self::Level => "Level",
            Self::Scale => "Scale",
            Self::Detail => "Detail level",
            Self::Phase => "Phase",
            Self::Template => "Template",
            Self::Sheet => "Sheet it is on",
            Self::Number => "Sheet number",
            Self::Paper => "Paper size",
            Self::DrawnBy => "Drawn by",
            Self::CheckedBy => "Checked by",
            Self::Date => "Date",
            Self::Category => "Category",
            Self::Own(_) => "Parameter",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Test {
    Is,
    IsNot,
    Contains,
    Lacks,
    Begins,
    /// There is anything at all.
    Filled,
    Empty,
}

impl Test {
    pub const ALL: [Self; 7] = [
        Self::Is,
        Self::IsNot,
        Self::Contains,
        Self::Lacks,
        Self::Begins,
        Self::Filled,
        Self::Empty,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Is => "is",
            Self::IsNot => "is not",
            Self::Contains => "contains",
            Self::Lacks => "does not contain",
            Self::Begins => "begins with",
            Self::Filled => "has a value",
            Self::Empty => "has no value",
        }
    }

    /// Whether it compares with anything.
    pub fn needs_text(self) -> bool {
        !matches!(self, Self::Filled | Self::Empty)
    }

    fn passes(self, value: &str, text: &str) -> bool {
        let (value, text) = (value.to_lowercase(), text.trim().to_lowercase());
        match self {
            Self::Is => value == text,
            Self::IsNot => value != text,
            Self::Contains => value.contains(&text),
            Self::Lacks => !value.contains(&text),
            Self::Begins => value.starts_with(&text),
            Self::Filled => !value.is_empty(),
            Self::Empty => value.is_empty(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowseRule {
    pub fact: Fact,
    pub test: Test,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// A folder for each value of a fact, or for how its values begin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Grouping {
    pub by: Fact,
    /// How many characters count, if not all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leading: Option<u8>,
}

/// A named way to sort the contents of a shelf.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Arrangement {
    pub shelf: Shelf,
    pub name: String,
    /// At most one of a shelf is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub active: bool,
    /// What passes all of these is shown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<BrowseRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Grouping>,
    pub sort: Fact,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
}

impl Arrangement {
    pub const MOST_RULES: usize = 3;
    pub const MOST_GROUPS: usize = 6;

    pub fn new(shelf: Shelf, name: &str) -> Self {
        let by = match shelf {
            Shelf::Views => Fact::Kind,
            Shelf::Sheets => Fact::Number,
            Shelf::Schedules => Fact::Category,
        };
        let sort = match shelf {
            Shelf::Sheets => Fact::Number,
            _ => Fact::Name,
        };
        Self {
            shelf,
            name: name.into(),
            active: false,
            rules: vec![],
            groups: vec![Grouping {
                by,
                // Such as A101 and A102 together.
                leading: (shelf == Shelf::Sheets).then_some(1),
            }],
            sort,
            descending: false,
        }
    }

    fn check(&self, doc: &Document) -> Result<()> {
        check_name(&self.name)?;
        let wrong = |why: &str| Err(Error::InvalidValue(why.into()));
        if self.rules.len() > Self::MOST_RULES {
            return wrong("the browser is filtered by three rules at most");
        }
        if self.groups.len() > Self::MOST_GROUPS {
            return wrong("the browser is grouped six deep at most");
        }
        if self.groups.iter().any(|g| g.leading == Some(0)) {
            return wrong("a folder needs at least one character to go by");
        }
        let facts = self.rules.iter().map(|r| r.fact);
        let facts = facts.chain(self.groups.iter().map(|g| g.by));
        let mut facts = facts.chain([self.sort]);
        let own = doc.parameters_for(self.shelf.category());
        let is_here = |f| match f {
            Fact::Own(id) => own.contains(&id),
            usual => self.shelf.facts().contains(&usual),
        };
        match facts.all(is_here) {
            true => Ok(()),
            false => wrong("the browser cannot be sorted by that here"),
        }
    }
}

pub(crate) fn check_arrangements(doc: &Document, all: &[Arrangement]) -> Result<()> {
    for (i, one) in all.iter().enumerate() {
        one.check(doc)?;
        let mut others = all[..i].iter().filter(|o| o.shelf == one.shelf);
        if others.clone().any(|o| o.name == one.name) {
            return Err(Error::DuplicateName(one.name.clone()));
        }
        if one.active && others.any(|o| o.active) {
            return Err(Error::InvalidValue(
                "only one way to sort the browser is in use at a time".into(),
            ));
        }
    }
    Ok(())
}

/// Something that the browser lists.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Listed {
    Plan(ElementId),
    /// An elevation, section or, if `None`, the 3D view.
    Upright(Option<Side>),
    Sheet(ElementId),
    Schedule(ElementId),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Branch {
    /// Empty if its contents say nothing about what it goes by.
    Folder(String, Vec<Branch>),
    Item(Listed),
}

/// In the order that people count in, so that 10 comes after 9.
fn by_number(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    let number = |text: &mut std::iter::Peekable<std::str::Chars<'_>>| {
        let mut digits = String::new();
        while let Some(c) = text.next_if(char::is_ascii_digit) {
            digits.push(c);
        }
        let short = digits.trim_start_matches('0').to_string();
        (short.len(), short)
    };
    loop {
        let digits = |c: Option<&char>| c.is_some_and(char::is_ascii_digit);
        let order = match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            _ if digits(a.peek()) && digits(b.peek()) => number(&mut a).cmp(&number(&mut b)),
            (Some(x), Some(y)) => {
                a.next();
                b.next();
                x.to_lowercase().cmp(y.to_lowercase())
            }
        };
        if order.is_ne() {
            return order;
        }
    }
}

impl Document {
    /// The way that a shelf is sorted now, if not as usual.
    pub fn arrangement(&self, shelf: Shelf) -> Option<Arrangement> {
        let mut all = self.project().browsing.into_iter();
        all.find(|a| a.active && a.shelf == shelf)
    }

    fn listed(&self, shelf: Shelf) -> Vec<Listed> {
        match shelf {
            Shelf::Views => {
                let plans = self.views().into_iter().map(|(id, _)| Listed::Plan(id));
                let sides = crate::Facing::ALL.map(Side::Facing).into_iter();
                let sides = sides.chain(self.sections().into_iter().map(Side::Section));
                let named = self.named_views().into_iter().map(Side::Model).map(Some);
                let uprights = sides
                    .map(Some)
                    .chain([None])
                    .chain(named)
                    .map(Listed::Upright);
                plans.chain(uprights).collect()
            }
            Shelf::Sheets => self.sheets().into_iter().map(Listed::Sheet).collect(),
            Shelf::Schedules => self.schedules().into_iter().map(Listed::Schedule).collect(),
        }
    }

    /// The view or sheet that has an element of its own, as the browser lists it.
    pub(crate) fn listed_as(&self, id: ElementId) -> Option<Listed> {
        Some(match self.record(id).ok()? {
            crate::model::Record::Sheet(_) => Listed::Sheet(id),
            crate::model::Record::View(_) => Listed::Plan(id),
            crate::model::Record::Upright(u) if u.name.is_some() => {
                Listed::Upright(Some(Side::Model(id)))
            }
            _ if self.sections().contains(&id) => Listed::Upright(Some(Side::Section(id))),
            _ => return None,
        })
    }

    /// The views and sheets with elements of their own, that lists can have.
    pub(crate) fn listable(&self, shelf: Shelf) -> Vec<ElementId> {
        let ids = self.listed(shelf).into_iter().filter_map(|l| match l {
            Listed::Plan(id) | Listed::Sheet(id) => Some(id),
            Listed::Upright(Some(Side::Section(id) | Side::Model(id))) => Some(id),
            _ => None,
        });
        ids.collect()
    }

    /// What a view or sheet says for one of the parameters of a list of them.
    pub(crate) fn listed_value(&self, id: ElementId, parameter: crate::BuiltIn) -> Option<String> {
        use crate::BuiltIn as B;
        let of = self.listed_as(id)?;
        let sheet = matches!(of, Listed::Sheet(_));
        let fact = match parameter {
            B::SheetNumber if sheet => Fact::Number,
            B::SheetName if sheet => Fact::Name,
            B::SheetNumber => Fact::Sheet,
            B::SheetName => {
                let number = self.known(of, Fact::Sheet)?;
                let mut sheets = self.sheets().into_iter().filter_map(|s| self.sheet(s).ok());
                return sheets.find(|s| s.number == number).map(|s| s.name.clone());
            }
            B::SheetSize => Fact::Paper,
            B::DrawnBy => Fact::DrawnBy,
            B::CheckedBy => Fact::CheckedBy,
            B::SheetIssueDate => Fact::Date,
            B::ViewName => Fact::Name,
            B::ViewType => Fact::Kind,
            B::AssociatedLevel => Fact::Level,
            B::ViewScale => Fact::Scale,
            B::ViewDetail => Fact::Detail,
            B::ViewPhase => Fact::Phase,
            B::ViewTemplate => Fact::Template,
            _ => return None,
        };
        self.known(of, fact)
    }

    /// What is said about something listed, or nothing if it has no such thing.
    pub fn fact(&self, of: Listed, fact: Fact) -> String {
        self.known(of, fact).unwrap_or_default()
    }

    fn known(&self, of: Listed, fact: Fact) -> Option<String> {
        let name = |id: ElementId| self.name(id).ok().map(String::from);
        if let Fact::Own(id) = fact {
            return Some(self.in_words(&self.own_value(of, id)?));
        }
        if fact == Fact::Sheet {
            let placed = match of {
                Listed::Plan(id) => Placed::Plan(id),
                Listed::Upright(Some(Side::Facing(facing))) => Placed::Elevation(facing),
                Listed::Upright(Some(Side::Section(id))) => Placed::Section(id),
                Listed::Upright(Some(Side::Model(id))) => Placed::Saved(id),
                Listed::Upright(None) => Placed::Model,
                Listed::Schedule(id) => Placed::Schedule(id),
                Listed::Sheet(_) | Listed::Upright(Some(Side::Sheet(_))) => return None,
            };
            // Some may be on several. The first will do.
            let mut sheets = self.sheets().into_iter();
            let mut sheets = sheets.by_ref().filter_map(|id| self.sheet(id).ok());
            let on = sheets.find(|s| s.viewports.iter().any(|v| v.view == placed))?;
            return Some(on.number.clone());
        }
        match of {
            Listed::Plan(id) => {
                let kind = self.view_kind(id).ok()?;
                let settings = self.view_settings(id).ok()?;
                match fact {
                    Fact::Name => name(id),
                    Fact::Level => name(kind.level()),
                    Fact::Scale => Some(format!("1 : {}", settings.scale)),
                    Fact::Detail => Some(self.detail_level(&settings).name().into()),
                    Fact::Phase => name(self.phase_of(id)?),
                    Fact::Template => name(self.template_of(id)?),
                    Fact::Kind => Some(
                        match kind {
                            ViewKind::FloorPlan { .. } => "Floor Plans",
                            ViewKind::CeilingPlan { .. } => "Ceiling Plans",
                            ViewKind::AreaPlan { .. } => "Area Plans",
                        }
                        .into(),
                    ),
                    _ => None,
                }
            }
            Listed::Upright(side) => match (fact, side) {
                (Fact::Name, Some(Side::Facing(facing))) => Some(facing.name().into()),
                (Fact::Name, Some(Side::Section(id) | Side::Model(id))) => name(id),
                (Fact::Name, None) => Some("3D View".into()),
                (Fact::Template, side) => name(self.upright(side).template?),
                (Fact::Detail, side) => Some(self.upright(side).detail_level().name().into()),
                (Fact::Kind, Some(Side::Facing(_))) => Some("Elevations".into()),
                (Fact::Kind, Some(Side::Section(id))) if self.is_legend(id) => {
                    Some("Legends".into())
                }
                (Fact::Kind, Some(Side::Section(id))) if self.is_drafting_view(id) => {
                    Some("Drafting Views".into())
                }
                (Fact::Kind, Some(Side::Section(_))) => Some("Sections".into()),
                (Fact::Kind, None | Some(Side::Model(_))) => Some("3D Views".into()),
                _ => None,
            },
            Listed::Sheet(id) => {
                let sheet = self.sheet(id).ok()?;
                Some(match fact {
                    Fact::Name => sheet.name.clone(),
                    Fact::Number => sheet.number.clone(),
                    Fact::Paper => self.sheet_size_name(sheet),
                    Fact::DrawnBy => sheet.drawn_by.clone(),
                    Fact::CheckedBy => sheet.checked_by.clone(),
                    Fact::Date => sheet.date.clone(),
                    _ => return None,
                })
            }
            Listed::Schedule(id) => match fact {
                Fact::Name => name(id),
                Fact::Category => Some(self.schedule(id).ok()?.category.name().into()),
                _ => None,
            },
        }
    }

    /// The contents of a shelf in their folders.
    pub fn arranged(&self, by: &Arrangement) -> Vec<Branch> {
        let passes = |item: &Listed| {
            let mut rules = by.rules.iter();
            rules.all(|r| r.test.passes(&self.fact(*item, r.fact), &r.text))
        };
        let listed = self.listed(by.shelf).into_iter().filter(passes);
        let mut items: Vec<_> = listed
            .map(|item| {
                let folders = by.groups.iter().map(|g| {
                    let value = self.fact(item, g.by);
                    match g.leading {
                        Some(n) => value.chars().take(n.into()).collect(),
                        None => value,
                    }
                });
                let folders: Vec<String> = folders.collect();
                (folders, self.fact(item, by.sort), item)
            })
            .collect();
        items.sort_by(|a, b| {
            let pairs = a.0.iter().zip(&b.0);
            let folders = pairs.map(|(a, b)| {
                // What has nothing to say goes last.
                a.is_empty().cmp(&b.is_empty()).then(by_number(a, b))
            });
            let sorted = by_number(&a.1, &b.1);
            let sorted = if by.descending {
                sorted.reverse()
            } else {
                sorted
            };
            folders.fold(Ordering::Equal, Ordering::then).then(sorted)
        });
        let mut out = vec![];
        for (folders, _, item) in items {
            let mut inside = &mut out;
            for folder in folders {
                let same = matches!(inside.last(), Some(Branch::Folder(f, _)) if *f == folder);
                if !same {
                    inside.push(Branch::Folder(folder, vec![]));
                }
                let Some(Branch::Folder(_, next)) = inside.last_mut() else {
                    unreachable!("there is one now");
                };
                inside = next;
            }
            inside.push(Branch::Item(item));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted_the_way_people_count() {
        let mut names = ["L10", "L2", "l1", "L", "A2b", "A02a", ""];
        names.sort_by(|a, b| by_number(a, b));
        assert_eq!(names, ["", "A02a", "A2b", "L", "l1", "L2", "L10"]);
    }
}
