//! Where the API's settings come from. Locally: the environment (and
//! services/api/.env). On Lambda, the secret values live in one AWS Secrets
//! Manager secret named by `STACKSPAN_SECRETS_ARN`, a JSON object; everything
//! else is a plain environment variable that Terraform sets.

use std::collections::HashMap;

/// The only names the secret may set. Anything else in it is ignored, so the
/// secret can't change, say, `WEB_ORIGIN` or the table name.
const SECRET_NAMES: &[&str] = &[
    "GITHUB_CLIENT_SECRET",
    "GITHUB_APP_PRIVATE_KEY",
    "GITHUB_WEBHOOK_SECRET",
    "SESSION_SECRET",
];

pub struct Settings {
    secrets: HashMap<String, String>,
}

impl Settings {
    /// Reads the secret when `STACKSPAN_SECRETS_ARN` is set. A secret that is
    /// named but can't be read stops the API: running without it would only
    /// fail later and less clearly.
    pub async fn load() -> Result<Self, String> {
        let Some(arn) = std::env::var("STACKSPAN_SECRETS_ARN")
            .ok()
            .filter(|arn| !arn.is_empty())
        else {
            return Ok(Self {
                secrets: HashMap::new(),
            });
        };
        let config = aws_config::load_from_env().await;
        let client = aws_sdk_secretsmanager::Client::new(&config);
        let value = client
            .get_secret_value()
            .secret_id(&arn)
            .send()
            .await
            .map_err(|err| {
                format!(
                    "couldn't read STACKSPAN_SECRETS_ARN: {}",
                    aws_sdk_secretsmanager::error::DisplayErrorContext(&err)
                )
            })?;
        let text = value
            .secret_string()
            .ok_or("STACKSPAN_SECRETS_ARN has no string value")?;
        Self::from_json(text)
    }

    fn from_json(text: &str) -> Result<Self, String> {
        let all: HashMap<String, String> = serde_json::from_str(text)
            .map_err(|_| "STACKSPAN_SECRETS_ARN must hold a JSON object of strings".to_string())?;
        let mut secrets = HashMap::new();
        for (name, value) in all {
            if SECRET_NAMES.contains(&name.as_str()) {
                if !value.is_empty() {
                    secrets.insert(name, value);
                }
            } else {
                // The name only, never the value.
                eprintln!("ignoring {name} in the secret: it isn't a secret setting");
            }
        }
        Ok(Self { secrets })
    }

    /// The secret's value when it has one, otherwise the environment's.
    pub fn get(&self, name: &str) -> Option<String> {
        self.secrets
            .get(name)
            .cloned()
            .or_else(|| std::env::var(name).ok())
    }

    /// Names the secret set, for the startup log.
    pub fn secret_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.secrets.keys().map(String::as_str).collect();
        names.sort_unstable();
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_secret_settings_are_taken_from_the_secret() {
        let settings = Settings::from_json(
            r#"{ "SESSION_SECRET": "s", "WEB_ORIGIN": "https://evil.example", "GITHUB_WEBHOOK_SECRET": "" }"#,
        )
        .unwrap();
        assert_eq!(settings.get("SESSION_SECRET").as_deref(), Some("s"));
        assert_eq!(settings.secret_names(), vec!["SESSION_SECRET"]);
        assert_ne!(
            settings.get("WEB_ORIGIN").as_deref(),
            Some("https://evil.example")
        );
        assert!(Settings::from_json("[1]").is_err());
    }
}
