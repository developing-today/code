//! Classify already-normalized license evidence without choosing a license.
//! Parsing/normalization, evidence persistence and publication policy are
//! separate responsibilities. Equality here is not an SPDX equivalence test.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LicenseDetection<'a> {
    NotRun,
    Unknown,
    Expression(&'a str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LicenseEvidence<'a> {
    pub declared: Option<&'a str>,
    pub detected: LicenseDetection<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LicenseEvidenceStatus {
    Unobserved,
    DeclaredOnly,
    DetectedOnly,
    Unknown,
    DeclaredWithUnknownDetection,
    Agree,
    Disagree,
}

impl LicenseEvidence<'_> {
    #[must_use]
    pub fn status(self) -> LicenseEvidenceStatus {
        use LicenseDetection::{Expression, NotRun, Unknown};
        use LicenseEvidenceStatus as Status;
        match (self.declared, self.detected) {
            (None, NotRun) => Status::Unobserved,
            (Some(_), NotRun) => Status::DeclaredOnly,
            (None, Unknown) => Status::Unknown,
            (Some(_), Unknown) => Status::DeclaredWithUnknownDetection,
            (None, Expression(_)) => Status::DetectedOnly,
            (Some(declared), Expression(detected)) if declared == detected => Status::Agree,
            (Some(_), Expression(_)) => Status::Disagree,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LicenseDetection, LicenseEvidence, LicenseEvidenceStatus};

    #[test]
    fn absence_and_explicit_unknown_are_different_with_or_without_a_declaration() {
        use LicenseDetection::{NotRun, Unknown};
        use LicenseEvidenceStatus as Status;
        for (declared, detected, expected) in [
            (None, NotRun, Status::Unobserved),
            (None, Unknown, Status::Unknown),
            (Some("MIT"), NotRun, Status::DeclaredOnly),
            (Some("MIT"), Unknown, Status::DeclaredWithUnknownDetection),
        ] {
            assert_eq!(LicenseEvidence { declared, detected }.status(), expected);
        }
    }

    #[test]
    fn comparison_never_rewrites_declared_or_detected_expression() {
        use LicenseDetection::Expression;
        use LicenseEvidenceStatus as Status;
        for (declared, detected, expected) in [
            (None, Expression("MIT"), Status::DetectedOnly),
            (Some("MIT"), Expression("MIT"), Status::Agree),
            (Some("MIT"), Expression("Apache-2.0"), Status::Disagree),
        ] {
            let evidence = LicenseEvidence { declared, detected };
            assert_eq!(evidence.status(), expected);
            assert_eq!(evidence.declared, declared);
            assert_eq!(evidence.detected, detected);
        }
    }
}
