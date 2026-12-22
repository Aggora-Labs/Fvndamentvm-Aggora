//! Every refusal names its check. The variants are the rows of the legal-encoding table (README) and the steps of the verifier.

use core::fmt;

/// Why a proof, a public input, a key or a verification was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The proof is not exactly 512 bytes.
    ProofLength { got: usize },
    /// A point slot carries flag bits `00` (gnark's uncompressed form): not a legal compressed point.
    PointUncompressed { slot: &'static str },
    /// A point slot carries flag bits `01` (the identity): refused in every slot of a proof (start gate, README).
    PointIdentity { slot: &'static str },
    /// A point's `x` coordinate is `>= p`: gnark's older readers REDUCED it, which would give two encodings of one proof.
    PointXNotCanonical { slot: &'static str },
    /// `x^3 + b` has no square root: the point is not on the curve.
    PointNotOnCurve { slot: &'static str },
    /// The point is on the curve but not in the prime-order subgroup.
    PointNotInSubgroup { slot: &'static str },
    /// The sign flag does not describe the `y` that was recovered (a second encoding of one point).
    PointSignFlag { slot: &'static str },
    /// A scalar slot is `>= r`.
    ScalarNotCanonical { slot: &'static str },
    /// Parsed, re-encoded, and not equal to the input: a second encoding of one proof. Unreachable if every rule above holds.
    NotTheOnlyEncoding,
    /// The number of public inputs is not the key's.
    PublicInputCount { got: usize, want: usize },
    /// A public input is `>= r`.
    PublicInputNotCanonical { index: usize },
    /// The verifying key bytes are refused, with the check that failed.
    Key(&'static str),
    /// The challenge ζ or a Lagrange denominator is degenerate (probability about 2^-238; gnark computes `1/0 = 0` there, this refuses).
    DegenerateChallenge,
    /// The batching challenge came out zero (probability 2^-254).
    DegenerateBatch,
    /// The linearisation's constant term does not equal the claimed opening of the linearised polynomial.
    AlgebraicRelation,
    /// The pairing equation of the batched KZG opening fails.
    OpeningCheck,
    /// An internal length mismatch (cannot happen: all lengths are fixed); a refusal rather than a panic.
    Internal,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::ProofLength { got } => write!(f, "ProofLength: {got} bytes, a proof is exactly 512"),
            Error::PointUncompressed { slot } => write!(f, "PointUncompressed: slot {slot} has flag bits 00"),
            Error::PointIdentity { slot } => write!(f, "PointIdentity: slot {slot} is the identity"),
            Error::PointXNotCanonical { slot } => write!(f, "PointXNotCanonical: slot {slot} has x >= p"),
            Error::PointNotOnCurve { slot } => write!(f, "PointNotOnCurve: slot {slot}"),
            Error::PointNotInSubgroup { slot } => write!(f, "PointNotInSubgroup: slot {slot}"),
            Error::PointSignFlag { slot } => write!(f, "PointSignFlag: slot {slot}"),
            Error::ScalarNotCanonical { slot } => write!(f, "ScalarNotCanonical: slot {slot} is >= r"),
            Error::NotTheOnlyEncoding => write!(f, "NotTheOnlyEncoding: re-encoding differs from the input"),
            Error::PublicInputCount { got, want } => write!(f, "PublicInputCount: {got} given, the key has {want}"),
            Error::PublicInputNotCanonical { index } => write!(f, "PublicInputNotCanonical: input {index} is >= r"),
            Error::Key(what) => write!(f, "Key: {what}"),
            Error::DegenerateChallenge => write!(f, "DegenerateChallenge"),
            Error::DegenerateBatch => write!(f, "DegenerateBatch"),
            Error::AlgebraicRelation => write!(f, "AlgebraicRelation: the linearisation does not open to its constant"),
            Error::OpeningCheck => write!(f, "OpeningCheck: the batched KZG pairing equation fails"),
            Error::Internal => write!(f, "Internal"),
        }
    }
}

impl std::error::Error for Error {}
