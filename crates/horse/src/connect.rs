//! `horse connect`: copy-paste setup for the tools that can use the address.

/// The tools there is setup for, by the name `horse connect <tool>` takes.
pub const TOOLS: &[&str] = &["claude", "opencode", "zed", "openai"];

fn one(tool: &str, port: u16, key: &str) -> String {
    let base = format!("http://127.0.0.1:{port}");
    match tool {
        // https://code.claude.com/docs/en/env-vars
        "claude" => format!(
            "Claude Code style tools (Anthropic API). Run in the shell that starts the tool:

export ANTHROPIC_BASE_URL={base}
export ANTHROPIC_AUTH_TOKEN={key}
export ANTHROPIC_MODEL=talk
export ANTHROPIC_DEFAULT_HAIKU_MODEL=quick

Tools that read ANTHROPIC_API_KEY instead take the same key there.
"
        ),
        // https://opencode.ai/docs/providers
        "opencode" => format!(
            r#"opencode. Put this in ~/.config/opencode/opencode.json, then pick horse/talk:

{{
  "$schema": "https://opencode.ai/config.json",
  "model": "horse/talk",
  "providers": {{
    "horse": {{
      "name": "Super Power Horse",
      "package": "@opencode/ai/providers/openai-compatible",
      "settings": {{
        "baseURL": "{base}/v1",
        "apiKey": "{key}"
      }},
      "models": {{ "talk": {{}}, "quick": {{}}, "see": {{}} }}
    }}
  }}
}}
"#
        ),
        // https://zed.dev/docs/ai/use-api-access#openai-compatible
        "zed" => format!(
            r#"Zed. Start Zed from a shell with
export HORSE_API_KEY={key}
(or paste the key in Agent Settings), and add this to settings.json:

{{
  "language_models": {{
    "openai_compatible": {{
      "horse": {{
        "api_url": "{base}/v1",
        "available_models": [
          {{ "name": "talk", "display_name": "Talk", "max_tokens": 32768 }},
          {{ "name": "quick", "display_name": "Quick", "max_tokens": 32768 }},
          {{ "name": "see", "display_name": "See", "max_tokens": 32768, "capabilities": {{ "images": true }} }}
        ]
      }}
    }}
  }}
}}
"#
        ),
        // https://github.com/openai/openai-python#usage (OPENAI_BASE_URL is read by the official SDKs)
        _ => format!(
            "Any OpenAI app or library:

export OPENAI_BASE_URL={base}/v1
export OPENAI_API_KEY={key}
"
        ),
    }
}

/// Everything, or just one tool's setup.
pub fn setup(tool: Option<&str>, port: u16, key: &str) -> Result<String, String> {
    match tool {
        Some(t) if TOOLS.contains(&t) => Ok(one(t, port, key)),
        Some(t) => Err(format!(
            "There is no setup for \"{t}\". Use one of: {}.",
            TOOLS.join(", ")
        )),
        None => {
            let mut s = format!("Address: http://127.0.0.1:{port}\nKey:     {key}\n");
            for t in TOOLS {
                s += &format!("\n{}", one(t, port, key));
            }
            Ok(s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_has_the_address_the_key_and_every_tool() {
        let s = setup(None, 4999, "horse-abc").unwrap();
        assert!(s.contains("http://127.0.0.1:4999") && s.contains("horse-abc"));
        for t in [
            "ANTHROPIC_BASE_URL",
            "opencode",
            "openai_compatible",
            "OPENAI_BASE_URL",
        ] {
            assert!(s.contains(t), "{t} missing");
        }
    }

    #[test]
    fn one_tool_gets_only_its_own_setup() {
        let s = setup(Some("claude"), 4999, "horse-abc").unwrap();
        assert!(s.contains("export ANTHROPIC_BASE_URL=http://127.0.0.1:4999\n"));
        assert!(s.contains("ANTHROPIC_AUTH_TOKEN=horse-abc") && s.contains("ANTHROPIC_MODEL=talk"));
        assert!(!s.contains("OPENAI_BASE_URL"));
        // the JSON ones paste as they are
        let json = |s: &str| -> serde_json::Value {
            serde_json::from_str(&s[s.find('{').unwrap()..=s.rfind('}').unwrap()]).unwrap()
        };
        let o = json(&setup(Some("opencode"), 4999, "horse-abc").unwrap());
        assert_eq!(
            o["providers"]["horse"]["settings"]["baseURL"],
            "http://127.0.0.1:4999/v1"
        );
        assert_eq!(o["providers"]["horse"]["settings"]["apiKey"], "horse-abc");
        let z = setup(Some("zed"), 4999, "horse-abc").unwrap();
        assert!(z.contains("HORSE_API_KEY=horse-abc"));
        assert_eq!(
            json(&z)["language_models"]["openai_compatible"]["horse"]["api_url"],
            "http://127.0.0.1:4999/v1"
        );
        let e = setup(Some("vim"), 4999, "k").unwrap_err();
        assert!(e.contains("vim") && e.contains("opencode"), "{e}");
    }
}
