//! Which rules each structural member is checked by, from what it is made of.

use std::collections::BTreeMap;

use crate::analysis::MemberResult;
use crate::concrete::{Cage, ConcreteGrade};
use crate::structure::{Profile, StructuralType, Stuff};
use crate::timber::TimberGrade;
use crate::{Category, CombinationResult, Document, ElementId, SteelRules};

/// How members are checked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MemberRules {
    pub steel: SteelRules,
    pub concrete: ConcreteGrade,
    pub timber: TimberGrade,
}

impl Default for MemberRules {
    fn default() -> Self {
        Self {
            steel: SteelRules::default(),
            concrete: ConcreteGrade::C30,
            timber: TimberGrade::C24,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MemberCheck {
    /// The share of its strength that is needed, and for what. Over 1 fails.
    Used { share: f64, by: &'static str },
    /// Concrete cannot be checked until it has reinforcement.
    NoBars,
    /// No rules here cover it.
    NotCovered,
}

impl MemberCheck {
    pub fn fails(&self) -> bool {
        matches!(self, Self::Used { share, .. } if *share > 1.0)
    }

    fn used((share, by): (f64, &'static str)) -> Self {
        Self::Used { share, by }
    }
}

impl Document {
    /// How hard each member is worked, in the order that they are listed in.
    pub fn check_strength(
        &self,
        result: &CombinationResult,
        rules: &MemberRules,
    ) -> Vec<MemberCheck> {
        let cages = self.cages();
        let lasting = self.is_lasting(result.combination);
        let members = result.members.iter();
        members
            .map(|m| self.check_member(m, rules, &cages, lasting))
            .collect()
    }

    /// Whether a combination has nothing in it but what is always there.
    fn is_lasting(&self, combination: ElementId) -> bool {
        let all = self.combinations();
        let found = all.iter().find(|(id, _)| *id == combination);
        found.is_some_and(|(_, c)| {
            let acting = c.factors.iter().filter(|(_, by)| *by != 0.0);
            let mut cases = acting.map(|(id, _)| self.load_case(*id));
            cases.all(|case| case.is_ok_and(|c| c.own_weight))
        })
    }

    fn check_member(
        &self,
        result: &MemberResult,
        rules: &MemberRules,
        cages: &BTreeMap<ElementId, Cage>,
        lasting: bool,
    ) -> MemberCheck {
        let id = result.element;
        let kind = self.type_of(id).ok().and_then(|t| self.structural_type(t));
        let Some(StructuralType::Member { profile, stuff }) = kind else {
            return MemberCheck::NotCovered;
        };
        let is_column = self.category(id) == Ok(Category::StructuralColumns);
        let used = match stuff {
            Stuff::Steel => self.steel_use(result, &rules.steel).map(|u| u.worst()),
            Stuff::Concrete => {
                let solid = matches!(profile, Profile::Rectangle { .. })
                    || is_column && matches!(profile, Profile::Round { .. });
                if !solid || self.category(id) == Ok(Category::BeamSystems) {
                    return MemberCheck::NotCovered;
                }
                let Some(cage) = cages.get(&id) else {
                    return MemberCheck::NoBars;
                };
                let grade = rules.concrete;
                let used = crate::concrete::check(result, &profile, cage, grade, is_column);
                used.map(|u| u.worst())
            }
            Stuff::Timber => {
                let Profile::Rectangle { width, height } = profile else {
                    return MemberCheck::NotCovered;
                };
                let held = rules.steel.restrained && !is_column;
                let size = (width, height);
                let used = crate::timber::check(result, size, rules.timber, held, lasting);
                Some(used.worst())
            }
        };
        used.map_or(MemberCheck::NotCovered, MemberCheck::used)
    }
}
