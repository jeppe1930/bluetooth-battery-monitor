//! Språket i gränssnittet. Varje text står på båda språken där den används: `pick` för fasta texter och `tr!`
//! för texter med värden.
//!
//! Valet gäller per tråd, så en tråd som skapar texter ska börja med `set`.

use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Swedish,
    English,
}

impl Lang {
    pub fn other(self) -> Self {
        match self {
            Self::Swedish => Self::English,
            Self::English => Self::Swedish,
        }
    }

    /// Som det sparas i inställningarna.
    pub fn code(self) -> &'static str {
        match self {
            Self::Swedish => "sv",
            Self::English => "en",
        }
    }

    /// Okända koder ger svenska.
    pub fn from_code(code: &str) -> Self {
        if code == "en" { Self::English } else { Self::Swedish }
    }
}

thread_local! {
    static LANG: Cell<Lang> = const { Cell::new(Lang::Swedish) };
}

pub fn get() -> Lang {
    LANG.get()
}

pub fn set(lang: Lang) {
    LANG.set(lang);
}

pub fn pick(swedish: &'static str, english: &'static str) -> &'static str {
    match get() {
        Lang::Swedish => swedish,
        Lang::English => english,
    }
}

/// Som `format!`, med en text per språk.
macro_rules! tr {
    ($swedish:literal, $english:literal) => {
        match $crate::logic::lang::get() {
            $crate::logic::lang::Lang::Swedish => format!($swedish),
            $crate::logic::lang::Lang::English => format!($english),
        }
    };
    ($swedish:literal, $english:literal, $($value:expr),+) => {
        match $crate::logic::lang::get() {
            $crate::logic::lang::Lang::Swedish => format!($swedish, $($value),+),
            $crate::logic::lang::Lang::English => format!($english, $($value),+),
        }
    };
}
pub(crate) use tr;
