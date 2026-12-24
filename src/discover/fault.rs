//! Why the catalogue came back with nothing, as one of the reasons there is a sentence for (the
//! phone's discover/fault.ts).

use super::core::ProblemCode;

/// A build's failure as far as it is read here: what the build itself said of it (the phone's
/// `discover` on the error: `taste`, `nothing`, `throttled`, `unreachable`, `offline`), that the
/// asking was called off, or that a request never left (`network`) or left and was not answered
/// in time (`slow`). Nothing here reads the sentence a failure came with, in any language.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fault {
    pub discover: Option<String>,
    pub aborted: bool,
    pub network: bool,
    pub slow: bool,
}

impl From<crate::web::Failure> for Fault {
    /// A request's own failure that got out as it was. The desktop's requests do not yet tell a
    /// request that never left from one that was not answered in time, so no answer is "never
    /// left", which `confirmed` then settles against the connection.
    fn from(failure: crate::web::Failure) -> Fault {
        match failure {
            crate::web::Failure::Stopped => Fault { aborted: true, ..Fault::default() },
            crate::web::Failure::Unreachable => Fault { network: true, ..Fault::default() },
            crate::web::Failure::Refused(_) | crate::web::Failure::Unreadable => Fault::default(),
        }
    }
}

/// Why the catalogue came back with nothing.
///
/// The build says which, on its failure, as `discover`. What it cannot say for certain is that
/// the computer is offline. It knows only that a request never left, which is also what a name
/// that would not resolve looks like with the connection up; so `offline` from here is "ask the
/// system", and [confirmed] is what is done with its answer.
pub fn problem_of(fault: &Fault, timed_out: bool) -> ProblemCode {
    if timed_out || fault.aborted {
        return ProblemCode::TimedOut;
    }
    match fault.discover.as_deref() {
        Some("taste") => return ProblemCode::NoTaste,
        Some("nothing") => return ProblemCode::Nothing,
        Some("throttled") => return ProblemCode::SlowDown,
        Some("unreachable") => return ProblemCode::Unreachable,
        Some("offline") => return ProblemCode::Offline,
        _ => {}
    }
    // Not the build's own failure: something under it that got out as it was.
    if fault.network {
        return if fault.slow { ProblemCode::Unreachable } else { ProblemCode::Offline };
    }
    ProblemCode::Failed
}

/// [code], with what the system says of its connection taken into account.
///
/// Only "offline" is in question, and only the system can settle it: with a connection that it
/// has itself checked, requests that went nowhere are the services' trouble and not the
/// listener's. Where it cannot be asked, the build is believed.
pub fn confirmed(code: ProblemCode, connected: Option<bool>) -> ProblemCode {
    if code == ProblemCode::Offline && connected == Some(true) { ProblemCode::Unreachable } else { code }
}
