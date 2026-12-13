use std::fmt;

use crate::ElementId;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    NotFound(ElementId),
    /// The element exists but is not the kind the operation needs.
    WrongKind {
        id: ElementId,
        expected: &'static str,
    },
    InvalidName(String),
    DuplicateName(String),
    InvalidValue(String),
    /// The value's data type differs from the parameter's.
    TypeMismatch {
        parameter: String,
    },
    /// The parameter does not exist on that element.
    NotApplicable {
        parameter: String,
    },
    ReadOnly {
        parameter: String,
    },
    /// Built-in content that cannot be renamed, deleted or extended this way.
    Locked(String),
    /// Something else still relies on this and cannot adapt.
    InUse(String),
    Formula(String),
    /// The file is damaged, or was not written by this program.
    BadFile(String),
    /// The file was saved by a later version, whose format is unknown.
    NewerFormat(u32),
    CircularReference(String),
    /// The elements cannot be built as constrained. The transaction rolls back.
    Unsatisfiable {
        elements: Vec<ElementId>,
        reason: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "element {id} does not exist"),
            Self::WrongKind { id, expected } => write!(f, "element {id} is not a {expected}"),
            Self::InvalidName(name) => write!(f, "{name:?} is not a valid name"),
            Self::DuplicateName(name) => write!(f, "the name {name:?} is already in use"),
            Self::InvalidValue(why) => f.write_str(why),
            Self::TypeMismatch { parameter } => {
                write!(f, "the value has the wrong data type for {parameter:?}")
            }
            Self::NotApplicable { parameter } => {
                write!(f, "the element has no parameter {parameter:?}")
            }
            Self::ReadOnly { parameter } => write!(f, "{parameter:?} is read-only"),
            Self::Locked(what) => write!(f, "{what} cannot be changed"),
            Self::InUse(what) => write!(f, "still in use: {what}"),
            Self::Formula(why) => write!(f, "formula error: {why}"),
            Self::BadFile(why) => write!(f, "this is not a usable Paramaxis file: {why}"),
            Self::NewerFormat(version) => write!(
                f,
                "this file was saved by a newer version of Paramaxis (format {version})"
            ),
            Self::CircularReference(name) => {
                write!(f, "the formula for {name:?} refers back to itself")
            }
            Self::Unsatisfiable { elements, reason } => {
                write!(f, "{reason} (elements:")?;
                for id in elements {
                    write!(f, " {id}")?;
                }
                write!(f, ")")
            }
        }
    }
}

impl Error {
    /// The same trouble with a formula, saying what it is the formula of.
    pub(crate) fn within(self, name: &str) -> Self {
        let why = match self {
            Self::Formula(why) => why,
            other => other.to_string(),
        };
        Self::Formula(format!("{name}: {why}"))
    }
}

impl std::error::Error for Error {}
