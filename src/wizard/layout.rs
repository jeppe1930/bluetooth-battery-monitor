//! Bygger varje sida som en lista av saker att rita. Ingen sida har eget tillstånd, allt kommer från `View`.

use super::canvas::{Color, Font, Rect};
use super::{Mode, Page};
use crate::installer::{APP_NAME, APP_VERSION};
use crate::logic::lang::{self, Lang, pick, tr};

/// Sidopanelen ser likadan ut i ljust och mörkt läge.
pub const SIDEBAR: Color = 0x0F172A;
const SIDEBAR_TEXT: Color = 0x94A3B8;
const VERSION_TEXT: Color = 0x475569;
pub const WHITE: Color = 0xFFFFFF;
/// Bakom vita symboler.
const GREEN: Color = 0x16A34A;
const RED: Color = 0xDC2626;

/// Färgerna som skiljer ljust och mörkt läge åt.
pub struct Palette {
    pub page: Color,
    pub text: Color,
    muted: Color,
    pub border: Color,
    /// Även knappar under muspekaren.
    pub footer: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub disabled: Color,
    pub disabled_text: Color,
    /// Länkar och markeringen runt det som har fokus.
    pub link: Color,
    success: Color,
    danger: Color,
    note: Color,
    pub track: Color,
}

pub static LIGHT: Palette = Palette {
    page: WHITE,
    text: 0x111827,
    muted: 0x6B7280,
    border: 0xD1D5DB,
    footer: 0xF3F4F6,
    accent: 0x2563EB,
    accent_hover: 0x1D4ED8,
    disabled: 0x93B4F5,
    disabled_text: WHITE,
    link: 0x2563EB,
    success: GREEN,
    danger: RED,
    note: 0xEFF6FF,
    track: 0xE5E7EB,
};

pub static DARK: Palette = Palette {
    page: 0x1E293B,
    text: 0xF1F5F9,
    muted: 0xA3B1C6,
    border: 0x64748B,
    footer: 0x172033,
    accent: 0x2563EB,
    accent_hover: 0x3B76F0,
    disabled: 0x334155,
    disabled_text: 0x94A3B8,
    link: 0x7DB4FB,
    success: 0x4ADE80,
    danger: 0xFCA5A5,
    note: 0x1E3A5F,
    track: 0x334155,
};

/// Fönstrets innehåll vid 96 DPI.
pub const SIZE: (f64, f64) = (780.0, 520.0);
/// Luft runt varje textrad, i pixlar oavsett skala.
const LABEL_PAD: i32 = 3;
/// Språkvalets delar.
const LANGUAGES: [&str; 3] = ["Eng", " / ", "Sv"];

/// Språkvalets delar med färg. Det valda språket är vitt.
pub fn language_parts() -> [(&'static str, Color); 3] {
    let color = |lang| if lang::get() == lang { WHITE } else { SIDEBAR_TEXT };
    let [english, separator, swedish] = LANGUAGES;
    [
        (english, color(Lang::English)),
        (separator, SIDEBAR_TEXT),
        (swedish, color(Lang::Swedish)),
    ]
}

/// Största radlängd, vid 96 DPI.
const WRAP: f64 = 476.0;

pub fn checkboxes() -> [&'static str; 3] {
    [
        pick(
            "Starta automatiskt när jag loggar in i Windows",
            "Start automatically when I sign in to Windows",
        ),
        pick("Skapa en genväg i Startmenyn", "Create a Start menu shortcut"),
        pick(
            "Starta appen när installationen är klar",
            "Start the app when the installation is done",
        ),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    UninstallInstead,
    Browse,
    Back,
    Primary,
    Cancel,
    Language,
}

impl Action {
    /// I den ordning som Tab går.
    pub const ALL: [Self; 6] = [
        Self::UninstallInstead,
        Self::Browse,
        Self::Back,
        Self::Primary,
        Self::Cancel,
        Self::Language,
    ];
}

/// Texter som är egna kontroller, så att skärmläsare hittar dem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// Sidans rubrik. För skärmläsare innehåller den hela sidans text.
    Heading,
    /// Ledtexten till textfältet.
    Field,
}

#[derive(Debug)]
pub enum Item {
    Fill(Rect, Color),
    Ellipse(Rect, Color),
    Text(Rect, Font, String, Color),
    Label(Label, Rect, Font, String, Color),
    Logo(i32, i32),
    Progress(Rect),
    Button {
        rect: Rect,
        text: String,
        action: Action,
        primary: bool,
        enabled: bool,
    },
    /// Klickbar text.
    Link(Rect, String, Action),
    /// Språkvalet, med det valda språket markerat.
    Language(Rect),
}

/// Platser för de riktiga kontrollerna på sidan Alternativ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Controls {
    pub field: Rect,
    pub checks: [Rect; 3],
}

/// En färdig sida.
pub struct Built {
    pub items: Vec<Item>,
    pub controls: Option<Controls>,
    /// Sidans text i läsordning, för skärmläsare.
    pub spoken: String,
}

/// Allt som påverkar hur en sida ser ut.
pub struct View<'a> {
    pub palette: &'static Palette,
    pub mode: Mode,
    pub page: Page,
    pub existing: Option<&'a str>,
    pub dir: &'a str,
    /// Ok = mappen går att använda. Båda är meddelandet under fältet.
    pub validation: &'a Result<String, String>,
    pub done_steps: &'a [String],
    pub current_step: Option<&'a str>,
    pub error: Option<&'a str>,
    pub log_file: &'a str,
}

pub struct Layout<'a> {
    scale: f64,
    /// (typsnitt, text, största bredd) ger bredd och höjd.
    measure: &'a dyn Fn(Font, &str, i32) -> (i32, i32),
    palette: &'static Palette,
    items: Vec<Item>,
    spoken: Vec<String>,
    /// Innehållets vänsterkant, bredd och nästa lediga rad.
    x: i32,
    width: i32,
    y: i32,
}

pub fn build(view: &View, scale: f64, measure: &dyn Fn(Font, &str, i32) -> (i32, i32)) -> Built {
    let mut l = Layout {
        scale,
        measure,
        palette: view.palette,
        items: Vec::new(),
        spoken: Vec::new(),
        x: 0,
        width: 0,
        y: 0,
    };
    let sidebar = l.sidebar(view);
    l.spoken.clear();
    l.x = sidebar + l.s(40.0);
    l.width = l.s(SIZE.0) - l.s(40.0) - l.x;
    l.y = l.s(36.0);
    let mut controls = None;
    match view.page {
        Page::Welcome => l.welcome(view),
        Page::Options => controls = Some(l.options(view)),
        Page::Confirm => l.confirm(view),
        Page::Nothing => l.heading(
            pick("Ingenting att avinstallera", "Nothing to uninstall"),
            &tr!(
                "{APP_NAME} är inte installerat för det här kontot.",
                "{APP_NAME} is not installed for this account."
            ),
        ),
        Page::Working => l.working(view),
        Page::Done => l.done(view),
    }
    l.footer(view, sidebar);
    Built {
        items: l.items,
        controls,
        spoken: l.spoken.join("\n"),
    }
}

impl Layout<'_> {
    fn s(&self, px: f64) -> i32 {
        (px * self.scale).round_ties_even() as i32
    }

    /// En textrad med luft runt om. Returnerar ytan.
    fn label_at(&mut self, x: i32, y: i32, wrap: i32, font: Font, text: &str, color: Color) -> Rect {
        let (w, h) = (self.measure)(font, text, wrap);
        let inner = Rect::new(x + LABEL_PAD, y + LABEL_PAD, w, h);
        self.items.push(Item::Text(inner, font, text.into(), color));
        let words = text.trim_start_matches(['✓', '●', '•', ' ']);
        if !words.is_empty() {
            self.spoken.push(words.into());
        }
        inner.inset(-LABEL_PAD)
    }

    /// Gör den senaste textraden till en egen kontroll.
    fn make_label(&mut self, label: Label) {
        if let Some(Item::Text(rect, font, text, color)) = self.items.pop() {
            self.items.push(Item::Label(label, rect, font, text, color));
        }
    }

    /// Textrad på nästa lediga plats, med `above` luft ovanför.
    fn label(&mut self, above: f64, font: Font, text: &str, color: Color) {
        let y = self.y + self.s(above);
        self.y = self.label_at(self.x, y, self.s(WRAP), font, text, color).bottom();
    }

    fn heading(&mut self, title: &str, subtitle: &str) {
        self.label(0.0, Font::Title, title, self.palette.text);
        self.make_label(Label::Heading);
        self.label(6.0, Font::Body, subtitle, self.palette.muted);
        self.y += self.s(18.0);
    }

    /// Returnerar panelens bredd, som styrs av den bredaste texten.
    fn sidebar(&mut self, view: &View) -> i32 {
        let steps = match view.mode {
            Mode::Install => vec![
                pick("Välkommen", "Welcome"),
                pick("Alternativ", "Options"),
                pick("Installerar", "Installing"),
                pick("Klart", "Done"),
            ],
            Mode::Uninstall => vec![
                pick("Bekräfta", "Confirm"),
                pick("Avinstallerar", "Uninstalling"),
                pick("Klart", "Done"),
            ],
        };
        let current = match view.page {
            Page::Welcome | Page::Confirm | Page::Nothing => 0,
            Page::Options => 1,
            Page::Working => steps.len() - 2,
            Page::Done => steps.len() - 1,
        };
        let height = self.s(SIZE.1);
        let x = self.s(24.0);
        let logo_y = self.s(32.0);
        self.items.push(Item::Logo(x + 2, logo_y + 2));
        let brand_y = logo_y + self.s(44.0) + 4 + self.s(10.0);
        let brand = self.label_at(
            x,
            brand_y,
            i32::MAX / 2,
            Font::Brand,
            "Bluetooth\nBattery Monitor",
            WHITE,
        );
        let mut right = brand.right();
        let mut y = brand.bottom() + self.s(34.0);
        for (i, name) in steps.iter().enumerate() {
            let (mark, color, font) = match i.cmp(&current) {
                std::cmp::Ordering::Less => ("✓", GREEN, Font::Side),
                std::cmp::Ordering::Equal => ("●", WHITE, Font::SideBold),
                std::cmp::Ordering::Greater => ("○", SIDEBAR_TEXT, Font::Side),
            };
            let text = format!("{mark}  {name}");
            let label = self.label_at(x, y + self.s(6.0), i32::MAX / 2, font, &text, color);
            right = right.max(label.right());
            y = label.bottom() + self.s(6.0);
        }
        let version = format!("v{APP_VERSION}");
        let (_, version_height) = (self.measure)(Font::Small, &version, i32::MAX / 2);
        let version_y = height - self.s(16.0) - version_height - 2 * LABEL_PAD;
        self.label_at(x, version_y, i32::MAX / 2, Font::Small, &version, VERSION_TEXT);

        let width = right + x;
        // Under arbetet och efteråt finns inget kvar att välja.
        if !matches!(view.page, Page::Working | Page::Done) {
            let (w, h) = (self.measure)(Font::Small, &LANGUAGES.concat(), i32::MAX / 2);
            let rect = Rect::new(width - self.s(24.0) - w, version_y + LABEL_PAD, w, h);
            self.items.push(Item::Language(rect));
        }
        self.items
            .insert(0, Item::Fill(Rect::new(0, 0, width, height), SIDEBAR));
        width
    }

    fn button(&mut self, rect: Rect, text: &str, action: Action, primary: bool, enabled: bool) {
        self.items.push(Item::Button {
            rect,
            text: text.into(),
            action,
            primary,
            enabled,
        });
    }

    fn footer(&mut self, view: &View, sidebar: i32) {
        let (width, height) = (self.s(SIZE.0), self.s(SIZE.1));
        let footer = Rect::new(sidebar, height - self.s(64.0), width - sidebar, self.s(64.0));
        self.items.push(Item::Fill(footer, self.palette.footer));
        self.items
            .push(Item::Fill(Rect { h: 1, ..footer }, self.palette.border));

        // Från vänster till höger: text, vad knappen gör, primär, aktiv.
        let ready = view.validation.is_ok();
        let buttons: Vec<(&str, Action, bool, bool)> = match view.page {
            Page::Welcome => vec![
                (pick("Nästa", "Next"), Action::Primary, true, true),
                (pick("Avbryt", "Cancel"), Action::Cancel, false, true),
            ],
            Page::Options => vec![
                (pick("Tillbaka", "Back"), Action::Back, false, true),
                (pick("Installera", "Install"), Action::Primary, true, ready),
                (pick("Avbryt", "Cancel"), Action::Cancel, false, true),
            ],
            Page::Confirm => vec![
                (pick("Avinstallera", "Uninstall"), Action::Primary, true, true),
                (pick("Avbryt", "Cancel"), Action::Cancel, false, true),
            ],
            Page::Working => vec![],
            Page::Nothing => vec![(pick("Stäng", "Close"), Action::Primary, true, true)],
            Page::Done if view.error.is_some() => vec![
                (pick("Visa loggen", "Show log"), Action::Back, false, true),
                (pick("Stäng", "Close"), Action::Primary, true, true),
            ],
            Page::Done => vec![(pick("Slutför", "Finish"), Action::Primary, true, true)],
        };
        let mut right = width - self.s(24.0);
        for (text, action, primary, enabled) in buttons.into_iter().rev() {
            if action != Action::Cancel {
                right -= self.s(8.0);
            }
            let (w, h) = (self.measure)(Font::Body, text, i32::MAX / 2);
            let (w, h) = (w + 50, h + 24);
            let y = footer.y + (footer.h - h + 1) / 2;
            self.button(Rect::new(right - w, y, w, h), text, action, primary, enabled);
            right -= w;
        }
    }

    fn welcome(&mut self, view: &View) {
        self.heading(
            pick("Välkommen", "Welcome"),
            pick(
                "Se batterinivån för dina Bluetooth-enheter direkt i aktivitetsfältet.",
                "See the battery level of your Bluetooth devices right in the taskbar.",
            ),
        );
        for line in [
            pick(
                "Visar lägsta nivå som ikon och alla enheter i menyn",
                "Shows the lowest level as an icon and all devices in the menu",
            ),
            pick(
                "Stöd för AirPods (vänster, höger och fodral)",
                "Supports AirPods (left, right and case)",
            ),
            pick(
                "Notis när en enhet börjar bli tom",
                "Notifies you when a device is running low",
            ),
            pick(
                "Installeras för ditt konto, ingen administratör behövs",
                "Installs for your account only, no administrator needed",
            ),
        ] {
            let y = self.y + self.s(4.0);
            let mark = self.label_at(self.x, y, self.width, Font::Bold, "✓", self.palette.success);
            let x = mark.right() + self.s(10.0);
            let text = self.label_at(x, y, self.width, Font::Body, line, self.palette.text);
            self.y = mark.bottom().max(text.bottom()) + self.s(4.0);
        }
        let Some(existing) = view.existing else { return };
        let text = tr!(
            "Redan installerad i:\n{existing}\nInstallationen uppdateras.",
            "Already installed in:\n{existing}\nThe installation will be updated."
        );
        let top = self.y + self.s(18.0);
        let (pad_x, pad_y) = (self.s(14.0), self.s(10.0));
        let wrap = self.s(450.0);
        let height = (self.measure)(Font::Small, &text, wrap).1 + 2 * LABEL_PAD + 2 * pad_y;
        self.items.push(Item::Fill(
            Rect::new(self.x, top, self.width, height),
            self.palette.note,
        ));
        self.label_at(self.x + pad_x, top + pad_y, wrap, Font::Small, &text, self.palette.text);

        let link = pick("Avinstallera i stället", "Uninstall instead");
        let (w, h) = (self.measure)(Font::Small, link, self.width);
        let rect = Rect::new(self.x + LABEL_PAD, top + height + self.s(10.0) + LABEL_PAD, w, h);
        self.items.push(Item::Link(rect, link.into(), Action::UninstallInstead));
    }

    fn options(&mut self, view: &View) -> Controls {
        self.heading(
            pick("Alternativ", "Options"),
            pick(
                "Välj var appen ska installeras och hur den ska startas.",
                "Choose where to install the app and how to start it.",
            ),
        );
        self.label(
            0.0,
            Font::Bold,
            pick("Installationsmapp", "Installation folder"),
            self.palette.text,
        );
        self.make_label(Label::Field);
        let y = self.y + self.s(6.0);
        let browse = pick("Bläddra…", "Browse…");
        let (text_width, text_height) = (self.measure)(Font::Body, browse, i32::MAX / 2);
        let (w, h) = (text_width + 38, text_height + 18);
        let field_height = text_height + 2 * self.s(6.0) + 2 * LABEL_PAD;
        let browse_rect = Rect::new(self.x + self.width - w, y + (field_height - h) / 2, w, h);
        self.button(browse_rect, browse, Action::Browse, false, true);
        let field = Rect::new(self.x, y, self.width - w - self.s(8.0), field_height);
        self.y = y + field_height;

        let (message, color) = match view.validation {
            Ok(message) => (message, self.palette.muted),
            Err(message) => (message, self.palette.danger),
        };
        self.label(6.0, Font::Small, message, color);
        self.y += self.s(16.0);
        let checks = checkboxes().map(|text| {
            let (w, h) = (self.measure)(Font::Body, text, self.width);
            let rect = Rect::new(self.x + 2, self.y + self.s(4.0), w + self.s(30.0), h + 2 * LABEL_PAD);
            self.y = rect.bottom() + self.s(4.0);
            rect
        });
        Controls { field, checks }
    }

    fn confirm(&mut self, view: &View) {
        self.heading(
            pick("Avinstallera", "Uninstall"),
            &tr!(
                "{APP_NAME} tas bort från den här datorn.",
                "{APP_NAME} will be removed from this computer."
            ),
        );
        self.label(
            0.0,
            Font::Bold,
            pick("Följande tas bort", "The following will be removed"),
            self.palette.text,
        );
        self.y += self.s(6.0);
        for line in [
            view.existing.unwrap_or_default(),
            pick(
                "Autostart, genväg, inställningar och registerpost",
                "Autostart, shortcut, settings and registry entry",
            ),
            pick("Loggfiler", "Log files"),
        ] {
            self.label(2.0, Font::Body, &format!("•   {line}"), self.palette.text);
            self.y += self.s(2.0);
        }
    }

    fn working(&mut self, view: &View) {
        let title = match view.mode {
            Mode::Install => pick("Installerar…", "Installing…"),
            Mode::Uninstall => pick("Avinstallerar…", "Uninstalling…"),
        };
        self.heading(
            title,
            pick(
                "Det här tar en liten stund. Stäng inte fönstret.",
                "This takes a moment. Do not close the window.",
            ),
        );
        let bar = Rect::new(self.x, self.y, self.s(480.0), self.s(8.0));
        self.items.push(Item::Progress(bar));
        self.y = bar.bottom() + self.s(16.0);
        for step in view.done_steps {
            self.label(2.0, Font::Body, &format!("✓   {step}"), self.palette.success);
            self.y += self.s(2.0);
        }
        if let Some(step) = view.current_step {
            self.label(2.0, Font::Bold, &format!("●   {step}…"), self.palette.text);
        }
    }

    fn done(&mut self, view: &View) {
        let (mark, color) = if view.error.is_some() {
            ("✕", RED)
        } else {
            ("✓", GREEN)
        };
        let (x, y, size) = (self.x, self.y + self.s(8.0), self.s(64.0));
        let far = self.s(62.0);
        self.items
            .push(Item::Ellipse(Rect::new(x + 2, y + 2, far - 1, far - 1), color));
        let (w, h) = (self.measure)(Font::Mark, mark, size);
        let center = self.s(32.0);
        let rect = Rect::new(x + center - w / 2, y + center - h / 2, w, h);
        self.items.push(Item::Text(rect, Font::Mark, mark.into(), WHITE));
        self.y = y + size + self.s(14.0);

        let title = match (view.error, view.mode) {
            (Some(_), _) => pick("Något gick fel", "Something went wrong"),
            (None, Mode::Uninstall) => pick("Avinstallationen är klar", "The app has been uninstalled"),
            (None, Mode::Install) => pick("Installationen är klar", "The installation is complete"),
        };
        self.label(0.0, Font::Title, title, self.palette.text);
        self.make_label(Label::Heading);
        match (view.error, view.mode) {
            (Some(error), _) => {
                self.label(8.0, Font::Body, error, self.palette.text);
                self.label(
                    8.0,
                    Font::Body,
                    &tr!("Loggen finns i {}", "The log is in {}", view.log_file),
                    self.palette.muted,
                );
            }
            (None, Mode::Uninstall) => self.label(
                8.0,
                Font::Body,
                &tr!("{APP_NAME} är borttaget.", "{APP_NAME} has been removed."),
                self.palette.muted,
            ),
            (None, Mode::Install) => {
                let hint = pick(
                    "Ikonen visas i aktivitetsfältet. Om du inte ser den, klicka på pilen (^) och dra ut den.",
                    "The icon is shown in the taskbar. If you don't see it, click the arrow (^) and drag it out.",
                );
                self.label(8.0, Font::Body, hint, self.palette.muted);
                self.label(
                    8.0,
                    Font::Body,
                    &tr!("Installerad i {}", "Installed in {}", view.dir),
                    self.palette.muted,
                );
            }
        }
    }
}
