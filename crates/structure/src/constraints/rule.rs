//! The structural rules' codes: one definition, which the Datalog rules,
//! the mutations, the violations and every reader of a code take theirs
//! from.

/// Declares [`Rule`], one variant per code written as the code itself.
macro_rules! rules {
  ($($code:ident),+ $(,)?) => {
    /// A structural rule, by its stable code (`Q1`, `T3`, …). It is written,
    /// parsed, and serialized as its code: `"Q1".parse()` is `Rule::Q1`.
    #[derive(
      Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize,
    )]
    pub enum Rule {
      $(
        #[doc = concat!("`", stringify!($code), "`.")]
        $code,
      )+
    }

    impl Rule {
      /// The rule's code: `"Q1"`.
      pub const fn as_str(self) -> &'static str {
        match self {
          $(Rule::$code => stringify!($code),)+
        }
      }
    }

    impl std::str::FromStr for Rule {
      type Err = UnknownRule;

      fn from_str(code: &str) -> Result<Rule, UnknownRule> {
        match code {
          $(stringify!($code) => Ok(Rule::$code),)+
          _ => Err(UnknownRule(code.to_string())),
        }
      }
    }
  };
}

rules!(
    AD1, AD2, AD3, AD4, ATTACH, B23, B37, B43, B45, C3, DIGITS, E9, I1, I2, I3, I4, N1, N2, N3, N4,
    N5, N7, N8, N9, N10, N12, P1, P2, P3, P4, P5, P6, P7, P8, Q1, Q2, Q3, Q4, Q5, R1, R2, R3, R4,
    R5, R6, S1, S2, S3, S4, SCHEMA, T1, T2, T3, T4, T5, T6, T7, U1, U2, V1, V2, V3, V4, X1,
);

impl std::fmt::Display for Rule {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A code no structural rule has (`"Q9"`).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("no structural rule has the code {0:?}")]
pub struct UnknownRule(pub String);
