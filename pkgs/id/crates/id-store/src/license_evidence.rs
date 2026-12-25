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

/// One detector's assertion about an immutable artifact revision.
/// Construction alone does not authenticate any of these identifiers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DetectorAssertion<'a> {
    pub id: &'a str,
    pub artifact_revision: &'a str,
    pub classifier_profile: &'a str,
    pub detected: LicenseDetection<'a>,
}

/// A candidate replacement links to the exact assertion it corrects.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DetectorCorrection<'a> {
    pub supersedes: &'a str,
    pub assertion: DetectorAssertion<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CorrectionError {
    WrongPredecessor,
    ReusedId,
    DifferentRevision,
    DetectionNotRun,
}

impl<'a> DetectorCorrection<'a> {
    /// Validate lineage before presenting a revised comparison. The previous
    /// assertion remains unchanged; the caller must retain it and must check
    /// authentication, ordering and competing corrections outside this model.
    ///
    /// # Errors
    /// Rejects an incorrect predecessor, reused ID, different revision,
    /// or missing detection on either side of the correction.
    pub fn corrected_evidence(
        self,
        previous: &DetectorAssertion<'a>,
        declared: Option<&'a str>,
    ) -> Result<LicenseEvidence<'a>, CorrectionError> {
        if self.supersedes != previous.id {
            return Err(CorrectionError::WrongPredecessor);
        }
        if self.assertion.id == previous.id {
            return Err(CorrectionError::ReusedId);
        }
        if self.assertion.artifact_revision != previous.artifact_revision {
            return Err(CorrectionError::DifferentRevision);
        }
        if previous.detected == LicenseDetection::NotRun
            || self.assertion.detected == LicenseDetection::NotRun
        {
            return Err(CorrectionError::DetectionNotRun);
        }
        Ok(LicenseEvidence {
            declared,
            detected: self.assertion.detected,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CorrectionError, DetectorAssertion, DetectorCorrection, LicenseDetection, LicenseEvidence,
        LicenseEvidenceStatus,
    };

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
    const OLD: DetectorAssertion<'static> = DetectorAssertion {
        id: "detector-first",
        artifact_revision: "artifact-rev-7",
        classifier_profile: "scanner/1",
        detected: LicenseDetection::Expression("Apache-2.0"),
    };

    const NEW: DetectorAssertion<'static> = DetectorAssertion {
        id: "detector-correction",
        classifier_profile: "scanner/2",
        detected: LicenseDetection::Expression("MIT"),
        ..OLD
    };

    #[test]
    #[expect(clippy::unwrap_used)]
    fn correction_preserves_declaration_and_prior_detector_evidence() {
        let correction = DetectorCorrection {
            supersedes: OLD.id,
            assertion: NEW,
        };
        let prior = LicenseEvidence {
            declared: Some("MIT"),
            detected: OLD.detected,
        };
        assert_eq!(prior.status(), LicenseEvidenceStatus::Disagree);
        let updated = correction.corrected_evidence(&OLD, prior.declared).unwrap();
        assert_eq!(updated.status(), LicenseEvidenceStatus::Agree);
        assert_eq!(updated.declared, prior.declared);
        assert_eq!(correction.assertion.classifier_profile, "scanner/2");
        assert_eq!(prior.status(), LicenseEvidenceStatus::Disagree);
        assert_eq!(OLD.classifier_profile, "scanner/1");
    }

    #[test]
    fn correction_is_scoped_to_the_previous_assertion_and_exact_revision() {
        for (supersedes, assertion, expected) in [
            ("unrelated", NEW, CorrectionError::WrongPredecessor),
            (OLD.id, OLD, CorrectionError::ReusedId),
            (
                OLD.id,
                DetectorAssertion {
                    artifact_revision: "artifact-rev-8",
                    ..NEW
                },
                CorrectionError::DifferentRevision,
            ),
            (
                OLD.id,
                DetectorAssertion {
                    detected: LicenseDetection::NotRun,
                    ..NEW
                },
                CorrectionError::DetectionNotRun,
            ),
        ] {
            let error = DetectorCorrection {
                supersedes,
                assertion,
            }
            .corrected_evidence(&OLD, Some("MIT"));
            assert_eq!(error, Err(expected));
        }
    }
}
