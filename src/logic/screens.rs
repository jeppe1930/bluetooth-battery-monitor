//! Vilka skärmar batterinivån visas på, och var på aktivitetsfältet.

use super::lang::{pick, tr};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    /// Windows sökväg till skärmen. Samma efter omstart, till skillnad från numret.
    pub id: String,
    /// Tom om skärmen saknar namn, som den inbyggda i en bärbar dator.
    pub name: String,
    pub primary: bool,
}

/// Användarens val.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Primary,
    All,
    One(String),
}

const ALL: &str = "all";

impl Choice {
    pub fn from_setting(value: Option<String>) -> Self {
        match value {
            None => Self::Primary,
            Some(value) if value == ALL => Self::All,
            Some(id) => Self::One(id),
        }
    }

    pub fn setting(&self) -> Option<&str> {
        match self {
            Self::Primary => None,
            Self::All => Some(ALL),
            Self::One(id) => Some(id),
        }
    }

    /// Om nivån ska visas på varje skärm. Är den valda skärmen frånkopplad gäller huvudskärmen så länge.
    pub fn shown_on(&self, screens: &[Screen]) -> Vec<bool> {
        let connected = |id: &str| screens.iter().any(|s| s.id == id);
        screens
            .iter()
            .map(|screen| match self {
                Self::All => true,
                Self::One(id) if connected(id) => screen.id == *id,
                _ => screen.primary,
            })
            .collect()
    }
}

/// Skärmarnas namn i menyn. Skärmar med samma namn numreras.
pub fn labels(screens: &[Screen]) -> Vec<String> {
    let name = |s: &Screen| match s.name.trim() {
        "" => pick("Inbyggd skärm", "Built-in display").to_owned(),
        name => name.to_owned(),
    };
    let names: Vec<String> = screens.iter().map(name).collect();
    screens
        .iter()
        .enumerate()
        .map(|(i, screen)| {
            let same = |list: &[String]| list.iter().filter(|n| **n == names[i]).count();
            let mut label = names[i].clone();
            if same(&names) > 1 {
                label += &format!(" {}", same(&names[..=i]));
            }
            if screen.primary {
                label = tr!("{label} (huvudskärm)", "{label} (main display)");
            }
            label
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Platsen närmast till vänster om klockan, i hela fältets höjd. None om fältet står på högkant eller är för litet.
pub fn place(bar: Area, clock_left: i32, dpi: u32) -> Option<Area> {
    let width = scaled(32, dpi);
    let (bar_width, bar_height) = (bar.right - bar.left, bar.bottom - bar.top);
    let left = clock_left - width;
    (bar_width > bar_height && bar_height >= scaled(24, dpi) && left >= bar.left && clock_left <= bar.right).then_some(
        Area {
            left,
            right: clock_left,
            ..bar
        },
    )
}

/// Antal pixlar för ett mått vid 96 DPI.
pub fn scaled(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: &str, name: &str, primary: bool) -> Screen {
        Screen {
            id: id.into(),
            name: name.into(),
            primary,
        }
    }

    #[test]
    fn choice_follows_connected_screens() {
        let both = [screen("a", "", true), screen("b", "X", false)];
        assert_eq!(Choice::Primary.shown_on(&both), [true, false]);
        assert_eq!(Choice::All.shown_on(&both), [true, true]);
        let second = Choice::One("b".into());
        assert_eq!(second.shown_on(&both), [false, true]);
        assert_eq!(second.shown_on(&both[..1]), [true], "frånkopplad: huvudskärmen");
        assert_eq!(second.shown_on(&both), [false, true], "ansluten igen");
        assert!(second.shown_on(&[]).is_empty());
        for choice in [Choice::Primary, Choice::All, second] {
            assert_eq!(Choice::from_setting(choice.setting().map(str::to_owned)), choice);
        }
    }

    #[test]
    fn labels_tell_screens_apart() {
        let screens = [
            screen("a", "Dell", false),
            screen("b", " ", true),
            screen("c", "Dell", false),
        ];
        assert_eq!(labels(&screens), ["Dell 1", "Inbyggd skärm (huvudskärm)", "Dell 2"]);
    }

    #[test]
    fn placed_beside_the_clock() {
        let bar = Area {
            left: -2560,
            top: 511,
            right: 0,
            bottom: 559,
        };
        let placed = place(bar, -100, 96).unwrap();
        assert_eq!(
            (placed.left, placed.right, placed.top, placed.bottom),
            (-132, -100, 511, 559)
        );
        assert_eq!(place(bar, -100, 144).unwrap().left, -148);
        let upright = Area {
            right: -2500,
            bottom: 1500,
            ..bar
        };
        assert_eq!(place(upright, -2510, 96), None);
        assert_eq!(place(bar, 50, 96), None, "klockan ligger utanför fältet");
    }
}
