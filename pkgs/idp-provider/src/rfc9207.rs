//! RFC 9207 OAuth 2.0 Authorization Server Issuer Identification.
//!
//! A client that talks to more than one authorization server (or
//! that cannot otherwise rule out mix-up attacks) needs to know
//! which authorization server produced an authorization response.
//! RFC 9207 adds the `iss` authorization response parameter and the
//! `authorization_response_iss_parameter_supported` discovery
//! metadata parameter (RFC 8414) that advertises it.
//!
//! The validation contract (issue #24566, RFC 9207 §2):
//!
//! - When the server's discovery metadata sets
//!   `authorization_response_iss_parameter_supported` to `true`,
//!   every authorization response MUST carry `iss`, and the client
//!   MUST NOT proceed — in particular MUST NOT send the
//!   authorization code to the token endpoint — when it is missing.
//! - A present `iss` is validated by exact string comparison
//!   against the issuer identifier the client expected for this
//!   authorization flow. Issuer identifiers are case-sensitive and
//!   are compared byte-for-byte: no trailing-slash tolerance, no
//!   case folding, no normalization of any kind.
//! - When the server does not advertise support, `iss` is not
//!   required, but a value that arrives anyway is still validated:
//!   a mismatched `iss` is evidence of a mix-up (or a confused
//!   server) and is rejected rather than ignored.

/// Why an authorization response failed `iss` validation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IssError {
    /// Discovery advertised `iss` support but the response carried
    /// no `iss` parameter (RFC 9207 §2: the client MUST NOT process
    /// such a response further).
    MissingIss,
    /// The response carried an `iss` value that is not an exact
    /// string match for the expected issuer identifier.
    IssMismatch {
        /// The issuer the client expected for this flow.
        expected: String,
        /// The `iss` value the response actually carried.
        received: String,
    },
}

/// The client's `iss`-validation policy for one authorization
/// server, derived from that server's discovery metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssPolicy {
    /// The issuer identifier expected for this server (the `issuer`
    /// discovery value), compared byte-for-byte.
    pub expected_issuer: String,
    /// The server's `authorization_response_iss_parameter_supported`
    /// metadata value. Absent metadata means `false` (RFC 9207 §3:
    /// the parameter's default value is `false`).
    pub iss_parameter_supported: bool,
}

impl IssPolicy {
    /// Build a policy from discovery values: the `issuer` metadata
    /// and the optional `authorization_response_iss_parameter_supported`
    /// flag (`None` defaults to `false`, per RFC 9207 §3).
    pub fn from_discovery(issuer: &str, iss_parameter_supported: Option<bool>) -> IssPolicy {
        IssPolicy {
            expected_issuer: issuer.to_owned(),
            iss_parameter_supported: iss_parameter_supported.unwrap_or(false),
        }
    }

    /// Validate one authorization response's `iss` parameter.
    ///
    /// `iss` is the raw response parameter, `None` when absent.
    /// Returns `Ok(())` only when the response may proceed toward
    /// the token endpoint.
    pub fn validate(&self, iss: Option<&str>) -> Result<(), IssError> {
        match iss {
            None => {
                if self.iss_parameter_supported {
                    Err(IssError::MissingIss)
                } else {
                    Ok(())
                }
            }
            Some(value) => {
                // Exact string match: issuer identifiers are
                // case-sensitive and compared as-is (RFC 9207 §2).
                if value == self.expected_issuer {
                    Ok(())
                } else {
                    Err(IssError::IssMismatch {
                        expected: self.expected_issuer.clone(),
                        received: value.to_owned(),
                    })
                }
            }
        }
    }
}

/// The gate the callback handler applies before anything else:
/// the authorization code may be sent to the token endpoint only
/// when `iss` validation passes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallbackDecision {
    /// `iss` validation passed; the callback may proceed.
    Proceed,
    /// `iss` validation failed; abort the flow with this error and
    /// never send the code to the token endpoint.
    Reject(IssError),
}

/// Apply a policy to one callback's `iss` parameter and return the
/// proceed/reject decision for the token-endpoint step.
pub fn evaluate_callback(policy: &IssPolicy, iss: Option<&str>) -> CallbackDecision {
    match policy.validate(iss) {
        Ok(()) => CallbackDecision::Proceed,
        Err(e) => CallbackDecision::Reject(e),
    }
}
