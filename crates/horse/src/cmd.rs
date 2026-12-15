//! What `horse` was asked to do.

#[derive(Debug, PartialEq, Eq)]
pub enum Cmd {
    App,
    Toggle,
    /// Open the full app with every sheet.
    Open,
    Quit,
    Machine,
    Models,
    Key,
    /// Setup for other tools, all of them or the one named.
    Connect(Option<String>),
    Serve,
    /// Draw a picture from this description.
    Draw(String),
    /// Write down the words spoken in this recording.
    Listen(std::path::PathBuf),
    /// Say these words out loud, or write them spoken into `out`.
    Speak {
        text: String,
        out: Option<std::path::PathBuf>,
    },
    Help,
    Version,
}

pub const USAGE: &str = "Usage: horse [command]

  (none)    start Super Power Horse in the bar
  toggle    open or close the panel
  open      open the full app with every sheet
  quit      stop Super Power Horse and its engine
  machine   what this computer has
  models    the models here and their names
  key       the key other apps need
  connect   how to set up Claude Code style tools, opencode, Zed or any OpenAI app;
            connect T shows just tool T (claude, opencode, zed, openai)
  serve     run the models without the app, until Ctrl-C
  draw ...  draw a picture of what you describe, into Pictures
  listen F  write down the words spoken in recording F (sound or video)
  speak ... say the words out loud; speak -o F ... writes them spoken into F instead
  --version which version this is";

pub fn parse(args: &[String]) -> Result<Cmd, String> {
    match args.get(1).map(String::as_str) {
        None => Ok(Cmd::App),
        Some("toggle") => Ok(Cmd::Toggle),
        Some("open") => Ok(Cmd::Open),
        Some("quit") => Ok(Cmd::Quit),
        Some("machine") => Ok(Cmd::Machine),
        Some("models") => Ok(Cmd::Models),
        Some("key") => Ok(Cmd::Key),
        Some("serve") => Ok(Cmd::Serve),
        Some("connect") => match &args[2..] {
            [] => Ok(Cmd::Connect(None)),
            [t] => Ok(Cmd::Connect(Some(t.clone()))),
            _ => Err("Name one tool at a time: horse connect zed".into()),
        },
        Some("draw") => match args[2..].join(" ").trim() {
            "" => Err("Say what to draw: horse draw a red fox asleep in the snow".into()),
            d => Ok(Cmd::Draw(d.to_string())),
        },
        Some("listen") => match &args[2..] {
            [f] => Ok(Cmd::Listen(f.into())),
            [] => Err("Which recording? horse listen my-talk.mp3".into()),
            _ => Err("Give one recording at a time: horse listen my-talk.mp3".into()),
        },
        Some("speak") => {
            let (out, words) = match &args[2..] {
                [o] if o == "-o" => {
                    return Err("Give a file after -o: horse speak -o hello.wav Hello".into())
                }
                [o, file, words @ ..] if o == "-o" => (Some(file.into()), words),
                words => (None, words),
            };
            // `--` ends the options: what follows is said, even if it looks like one
            let words = match words {
                [dd, rest @ ..] if dd == "--" => rest,
                w => w,
            };
            match words.join(" ").trim() {
                "" => Err("Give the words to say: horse speak Good morning".into()),
                text => Ok(Cmd::Speak {
                    text: text.to_string(),
                    out,
                }),
            }
        }
        Some("help" | "-h" | "--help") => Ok(Cmd::Help),
        Some("version" | "-V" | "--version") => Ok(Cmd::Version),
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
        assert_eq!(parse(&args(&["open"])), Ok(Cmd::Open));
        assert_eq!(parse(&args(&["serve"])), Ok(Cmd::Serve));
        assert_eq!(parse(&args(&["quit"])), Ok(Cmd::Quit));
        assert_eq!(parse(&args(&["--help"])), Ok(Cmd::Help));
        assert_eq!(parse(&args(&["--version"])), Ok(Cmd::Version));
        assert_eq!(parse(&args(&["-V"])), Ok(Cmd::Version));
        assert_eq!(
            parse(&args(&["draw", "a", "red fox", "in snow"])),
            Ok(Cmd::Draw("a red fox in snow".into()))
        );
        assert!(parse(&args(&["draw"]))
            .unwrap_err()
            .contains("what to draw"));
    }
    #[test]
    fn listen_takes_one_file() {
        assert_eq!(
            parse(&args(&["listen", "my talk.mp3"])),
            Ok(Cmd::Listen("my talk.mp3".into()))
        );
        assert!(parse(&args(&["listen"]))
            .unwrap_err()
            .contains("Which recording"));
        assert!(parse(&args(&["listen", "a.mp3", "b.mp3"]))
            .unwrap_err()
            .contains("one recording"));
        assert!(USAGE.contains("listen"));
    }
    #[test]
    fn speak_takes_words_and_maybe_a_file() {
        assert_eq!(
            parse(&args(&["speak", "Good", "morning to you"])),
            Ok(Cmd::Speak {
                text: "Good morning to you".into(),
                out: None
            })
        );
        assert_eq!(
            parse(&args(&["speak", "-o", "my hello.wav", "Hello", "there"])),
            Ok(Cmd::Speak {
                text: "Hello there".into(),
                out: Some("my hello.wav".into())
            })
        );
        assert!(parse(&args(&["speak"]))
            .unwrap_err()
            .contains("horse speak Good morning"));
        assert!(parse(&args(&["speak", "-o", "a.wav"]))
            .unwrap_err()
            .contains("horse speak Good morning"));
        assert!(parse(&args(&["speak", "-o"]))
            .unwrap_err()
            .contains("file after -o"));
        assert!(USAGE.contains("speak -o F"));
        assert_eq!(
            parse(&args(&["speak", "--", "-o", "is", "a", "flag"])),
            Ok(Cmd::Speak {
                text: "-o is a flag".into(),
                out: None
            })
        );
    }
    #[test]
    fn connect_takes_maybe_a_tool() {
        assert_eq!(parse(&args(&["connect"])), Ok(Cmd::Connect(None)));
        assert_eq!(
            parse(&args(&["connect", "zed"])),
            Ok(Cmd::Connect(Some("zed".into())))
        );
        assert!(parse(&args(&["connect", "zed", "vim"])).is_err());
        assert!(USAGE.contains("connect"));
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
