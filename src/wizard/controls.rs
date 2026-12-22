//! Wizardens riktiga Windows-kontroller. Knappar, rubrik och ledtext ritas av wizarden, men är egna kontroller
//! så att tangentbord och skärmläsare fungerar.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemServices::SS_OWNERDRAW;
use windows::Win32::UI::Accessibility::{
    NotificationKind_ActionCompleted, NotificationProcessing_MostRecent, UiaClientsAreListening,
    UiaHostProviderFromHwnd, UiaRaiseNotificationEvent,
};
use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED, EM_SETMARGINS};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, HSTRING, PCWSTR, w};

use super::canvas::{Font, Fonts, Rect};
use super::layout::{Action, Label};
use crate::win::Result;

pub const ID_FIELD: usize = 100;
pub const ID_CHECK: usize = 101;
/// Plus knappens plats i `Action::ALL`.
pub const ID_BUTTON: usize = 200;
const COUNT: usize = 12;

/// Var och hur en kontroll visas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub rect: Rect,
    /// None lämnar kontrollens text som den är.
    pub text: Option<String>,
    pub enabled: bool,
}

#[derive(Clone, Copy)]
pub struct Handles {
    pub heading: HWND,
    pub field_label: HWND,
    pub field: HWND,
    pub checks: [HWND; 3],
    pub buttons: [HWND; 6],
}

impl Handles {
    /// Skapar alla kontroller, dolda. De skapas i den ordning som Tab och skärmläsare går; ledtexten måste stå
    /// direkt före textfältet för att bli dess namn.
    pub fn create(parent: HWND, fonts: &Fonts, dir: &str, checked: [bool; 3]) -> Result<Self> {
        let font = fonts.get(Font::Body);
        let create = |class: PCWSTR, text: &str, style: WINDOW_STYLE, id: usize| -> Result<HWND> {
            // SAFETY: klass och text lever under anropet, och föräldern är vårt fönster.
            unsafe {
                let control = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    &HSTRING::from(text),
                    WS_CHILD | style,
                    0,
                    0,
                    0,
                    0,
                    Some(parent),
                    Some(HMENU(id as *mut _)),
                    None,
                    None,
                )?;
                SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
                Ok(control)
            }
        };
        let label = || create(w!("STATIC"), "", WINDOW_STYLE(SS_OWNERDRAW.0), 0);
        // En egen grupp per kontroll: piltangenterna ska inte flytta fokus.
        let stop = WS_TABSTOP | WS_GROUP;
        let button = |action: Action| {
            let id = ID_BUTTON + action as usize;
            create(w!("BUTTON"), "", stop | WINDOW_STYLE(BS_OWNERDRAW as u32), id)
        };

        let heading = label()?;
        let uninstall_instead = button(Action::UninstallInstead)?;
        let field_label = label()?;
        let field = create(w!("EDIT"), dir, stop | WINDOW_STYLE(ES_AUTOHSCROLL as u32), ID_FIELD)?;
        let browse = button(Action::Browse)?;
        let mut checks = [HWND::default(); 3];
        for (i, check) in checks.iter_mut().enumerate() {
            let style = stop | WINDOW_STYLE(BS_AUTOCHECKBOX as u32);
            *check = create(w!("BUTTON"), "", style, ID_CHECK + i)?;
            let state = if checked[i] { BST_CHECKED } else { BST_UNCHECKED };
            // SAFETY: kontrollen är vår.
            unsafe { SendMessageW(*check, BM_SETCHECK, Some(WPARAM(state.0 as usize)), None) };
        }
        // SAFETY: kontrollen är vår. 3 = vänster och höger marginal, som sätts till 0.
        unsafe { SendMessageW(field, EM_SETMARGINS, Some(WPARAM(3)), Some(LPARAM(0))) };
        Ok(Self {
            heading,
            field_label,
            field,
            checks,
            buttons: [
                uninstall_instead,
                browse,
                button(Action::Back)?,
                button(Action::Primary)?,
                button(Action::Cancel)?,
                button(Action::Language)?,
            ],
        })
    }

    pub fn all(&self) -> [HWND; COUNT] {
        let mut all = [HWND::default(); COUNT];
        all[..3].copy_from_slice(&[self.heading, self.field_label, self.field]);
        all[3..6].copy_from_slice(&self.checks);
        all[6..].copy_from_slice(&self.buttons);
        all
    }

    pub fn button(&self, action: Action) -> HWND {
        self.buttons[action as usize]
    }

    pub fn label(&self, label: Label) -> HWND {
        match label {
            Label::Heading => self.heading,
            Label::Field => self.field_label,
        }
    }

    /// Knappen som är den här kontrollen.
    pub fn action(&self, control: HWND) -> Option<Action> {
        Action::ALL.into_iter().find(|&a| self.button(a) == control)
    }

    /// Läser upp text i skärmläsare, utan att flytta fokus.
    pub fn announce(&self, text: &str) {
        // SAFETY: rubriken är vår kontroll. Utan skärmläsare görs inget.
        unsafe {
            if UiaClientsAreListening().as_bool()
                && let Ok(provider) = UiaHostProviderFromHwnd(self.heading)
            {
                let _ = UiaRaiseNotificationEvent(
                    &provider,
                    NotificationKind_ActionCompleted,
                    NotificationProcessing_MostRecent,
                    &BSTR::from(text),
                    &BSTR::from("wizard"),
                );
            }
        }
    }
}

/// Visar och uppdaterar det som ändrats.
pub fn show(control: HWND, old: Option<&Placed>, new: &Placed) {
    // SAFETY: kontrollen är vår, och texten lever under anropet.
    unsafe {
        if old.map(|o| &o.text) != Some(&new.text)
            && let Some(text) = &new.text
        {
            let _ = SetWindowTextW(control, &HSTRING::from(text));
        }
        if old.is_none_or(|o| o.enabled != new.enabled) {
            let _ = EnableWindow(control, new.enabled);
        }
        if old.is_none_or(|o| o.rect != new.rect) {
            let r = new.rect;
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(control, None, r.x, r.y, r.w, r.h, flags);
        }
    }
}

pub fn hide(control: HWND) {
    // SAFETY: kontrollen är vår.
    let _ = unsafe { ShowWindow(control, SW_HIDE) };
}
