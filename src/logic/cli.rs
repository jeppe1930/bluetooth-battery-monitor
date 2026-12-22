//! Installerns kommandorad.

use super::lang::{pick, tr};

pub fn help() -> &'static str {
    pick(
        "\
Installera eller avinstallera Bluetooth Battery Monitor

  --uninstall      avinstallera
  --silent         kör utan GUI med standardval
  --dir MAPP       installationsmapp
  --no-autostart   starta inte appen vid inloggning
  --no-shortcuts   skapa ingen genväg i Startmenyn
  --no-start       starta inte appen efter installation
  -h, --help       visa den här hjälpen
",
        "\
Install or uninstall Bluetooth Battery Monitor

  --uninstall      uninstall
  --silent         run without the wizard, with default choices
  --dir FOLDER     installation folder
  --no-autostart   do not start the app when signing in
  --no-shortcuts   do not create a Start menu shortcut
  --no-start       do not start the app after installation
  -h, --help       show this help
",
    )
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub uninstall: bool,
    pub silent: bool,
    pub dir: Option<String>,
    pub no_autostart: bool,
    pub no_shortcuts: bool,
    pub no_start: bool,
    pub help: bool,
}

/// `args` utan programnamnet. Fel är ett meddelande till användaren.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--uninstall" => out.uninstall = true,
            "--silent" => out.silent = true,
            "--no-autostart" => out.no_autostart = true,
            "--no-shortcuts" => out.no_shortcuts = true,
            "--no-start" => out.no_start = true,
            "-h" | "--help" => out.help = true,
            "--dir" => match args.next() {
                Some(dir) if !dir.starts_with("--") => out.dir = Some(dir),
                _ => return Err(pick("--dir kräver en mapp", "--dir requires a folder").into()),
            },
            other => match other.strip_prefix("--dir=") {
                Some(dir) => out.dir = Some(dir.into()),
                None => return Err(tr!("okänt argument: {other}", "unknown argument: {other}")),
            },
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Args, String> {
        parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn flags() {
        assert_eq!(run(&[]), Ok(Args::default()));
        let args = run(&[
            "--silent",
            "--dir",
            "C:\\A b",
            "--no-autostart",
            "--no-shortcuts",
            "--no-start",
        ])
        .unwrap();
        assert!(args.silent && args.no_autostart && args.no_shortcuts && args.no_start && !args.uninstall);
        assert_eq!(args.dir.as_deref(), Some("C:\\A b"));
        assert_eq!(run(&["--dir=C:\\X"]).unwrap().dir.as_deref(), Some("C:\\X"));
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(run(&["--dir"]).is_err());
        assert!(run(&["--dir", "--silent"]).is_err());
        assert!(run(&["--slient"]).unwrap_err().contains("--slient"));
    }
}
