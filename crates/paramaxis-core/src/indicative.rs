//! What is said wherever results that are only indicative are shown or
//! written out, so that nobody takes them for a design.

/// Forces in the structure and the checks of its members.
pub const STRUCTURE: &str = "Indicative only: this is not a structural design. Forces are \
    linear elastic, for early sizing, and a qualified engineer must check the structure \
    before anything is built.";

/// What the rooms need in a year.
pub const ENERGY: &str = "Indicative only: an estimate for comparing early designs. It is \
    not a simulation, and does not show that any rules or standards are met.";

/// The heating and cooling that each room needs.
pub const LOADS: &str = "Indicative only: a steady-state estimate for early sizing. It is \
    not a design of heating or cooling, which an engineer must do.";
