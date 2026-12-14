//! What `horse` was asked to do.

#[derive(Debug, PartialEq, Eq)]
pub enum Cmd {
    App,
    Toggle,
    Quit,
    Machine,
    Models,
    Key,
    Serve,
    Help,
}

pub const USAGE: &str = "Usage: horse [command]

  (none)    start Super Power Horse in the bar
  toggle    open or close the panel
  quit      stop Super Power Horse and its engine
  machine   what this computer has
  models    the models here and their names
  key       the key other apps need
  serve     run the models without the app, until Ctrl-C";

pub fn parse(args: &[String]) -> Result<Cmd, String> {
    match args.get(1).map(String::as_str) {
        None => Ok(Cmd::App),
        Some("toggle") => Ok(Cmd::Toggle),
        Some("quit") => Ok(Cmd::Quit),
        Some("machine") => Ok(Cmd::Machine),
        Some("models") => Ok(Cmd::Models),
        Some("key") => Ok(Cmd::Key),
        Some("serve") => Ok(Cmd::Serve),
        Some("help" | "-h" | "--help") => Ok(Cmd::Help),
        Some(other) => Err(format!("horse has no command \"{other}\".\n\n{USAGE}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        std::iter::once("horse")
            .chain(a.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn no_command_starts_the_app() {
        assert_eq!(parse(&args(&[])), Ok(Cmd::App));
    }
    #[test]
    fn toggle_and_the_slice_1_commands() {
        assert_eq!(parse(&args(&["toggle"])), Ok(Cmd::Toggle));
        assert_eq!(parse(&args(&["serve"])), Ok(Cmd::Serve));
        assert_eq!(parse(&args(&["quit"])), Ok(Cmd::Quit));
        assert_eq!(parse(&args(&["--help"])), Ok(Cmd::Help));
    }
    #[test]
    fn a_typo_is_an_error_that_lists_the_commands() {
        let e = parse(&args(&["serv"])).unwrap_err();
        assert!(
            e.contains("serv") && e.contains("toggle") && e.contains("machine"),
            "{e}"
        );
    }
}
