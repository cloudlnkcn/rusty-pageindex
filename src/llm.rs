use anyhow::{Context, Result};
use async_openai::{Client, config::OpenAIConfig};
use std::time::Duration;
use tokio::time::timeout;

/// Default timeout for LLM requests (60 seconds)
const LLM_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub struct LlmClient {
    client: Client<OpenAIConfig>,
    base_url: Option<String>,
}

impl LlmClient {
    pub fn new(api_key: String, base_url: Option<String>) -> Self {
        let mut config = OpenAIConfig::default().with_api_key(api_key);

        if let Some(ref url) = base_url {
            config = config.with_api_base(url.clone());
        }

        let client = Client::with_config(config);
        Self { client, base_url }
    }

    pub async fn query(&self, model: &str, prompt: String) -> Result<String> {
        let request = async_openai::types::chat::CreateChatCompletionRequestArgs::default()
            .model(model)
            .messages([
                async_openai::types::chat::ChatCompletionRequestUserMessageArgs::default()
                    .content(prompt)
                    .build()?
                    .into(),
            ])
            .build()?;

        let chat = self.client.chat();
        let api_call = chat.create(request);

        let response = timeout(LLM_TIMEOUT, api_call)
            .await
            .with_context(|| {
                format!(
                    "LLM request timed out after {}s. Check if {} is reachable.",
                    LLM_TIMEOUT.as_secs(),
                    self.base_url.as_deref().unwrap_or("OpenAI API")
                )
            })?
            .with_context(|| self.format_api_error())?;

        let content = response
            .choices
            .first()
            .and_then(|c| c.message.content.clone())
            .unwrap_or_default();

        Ok(content)
    }

    fn format_api_error(&self) -> String {
        match &self.base_url {
            Some(url) if url.contains("localhost") || url.contains("127.0.0.1") => {
                format!(
                    "Failed to connect to local LLM at {}. Is Ollama running?\n\
                     Try: ollama serve",
                    url
                )
            }
            Some(url) => {
                format!(
                    "Failed to connect to LLM API at {}. Check your network and API credentials.",
                    url
                )
            }
            None => "Failed to connect to OpenAI API. Check your API key and network connection."
                .to_string(),
        }
    }
}
