use anyhow::{Result, anyhow};
use async_openai::{Client, config::OpenAIConfig, error::OpenAIError};
use std::time::Duration;
use tokio::time::timeout;

/// Default timeout for LLM requests (60 seconds)
const LLM_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub struct LlmClient {
    client: Client<OpenAIConfig>,
    base_url: Option<String>,
    semaphore: std::sync::Arc<tokio::sync::Semaphore>,
}

impl LlmClient {
    pub fn new(api_key: String, base_url: Option<String>) -> Self {
        let mut config = OpenAIConfig::default().with_api_key(api_key);

        if let Some(ref url) = base_url {
            config = config.with_api_base(url.clone());
        }

        let client = Client::with_config(config);
        Self { 
            client, 
            base_url,
            semaphore: std::sync::Arc::new(tokio::sync::Semaphore::new(10)), // Limit to 10 concurrent requests
        }
    }

    pub async fn query(&self, model: &str, prompt: String) -> Result<String> {
        // Acquire semaphore permit
        let _permit = self.semaphore.acquire().await?;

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

        let response = match timeout(LLM_TIMEOUT, api_call).await {
            Ok(Ok(resp)) => resp,
            Ok(Err(e)) => return Err(self.format_api_error(e, model)),
            Err(_) => {
                return Err(anyhow!(
                    "⏱️  Request timed out after {}s\n\n\
                     The LLM API at {} is not responding.\n\n\
                     Possible causes:\n\
                     • Network connectivity issues\n\
                     • API server is overloaded\n\
                     • Firewall blocking the connection\n\n\
                     Try: Check your internet connection or try again later.",
                    LLM_TIMEOUT.as_secs(),
                    self.base_url.as_deref().unwrap_or("api.openai.com")
                ));
            }
        };

        let content = response
            .choices
            .first()
            .and_then(|c| c.message.content.clone())
            .unwrap_or_default();

        Ok(content)
    }

    fn format_api_error(&self, error: OpenAIError, model: &str) -> anyhow::Error {
        let error_str = error.to_string();

        // Model not found
        if error_str.contains("model_not_found")
            || error_str.contains("does not exist")
            || error_str.contains("No model found")
        {
            return anyhow!(
                "🚫 Model '{}' not found\n\n\
                 The model you specified doesn't exist or you don't have access to it.\n\n\
                 Available OpenAI models:\n\
                 • gpt-4o          (best quality)\n\
                 • gpt-4o-mini     (fast & cheap) ⭐\n\
                 • gpt-4-turbo     (good balance)\n\
                 • gpt-3.5-turbo   (budget option)\n\n\
                 For Ollama, check available models with: ollama list\n\n\
                 Fix: rusty-page-indexer config --model gpt-4o-mini",
                model
            );
        }

        // Invalid API key
        if error_str.contains("invalid_api_key")
            || error_str.contains("Incorrect API key")
            || error_str.contains("401")
        {
            return anyhow!(
                "🔑 Invalid API key\n\n\
                 Your API key is incorrect or has been revoked.\n\n\
                 For OpenAI:\n\
                 1. Go to https://platform.openai.com/api-keys\n\
                 2. Create a new API key\n\
                 3. Run: rusty-page-indexer auth --api-key \"sk-...\"\n\n\
                 For Ollama (local):\n\
                 • Use: rusty-page-indexer auth --api-key \"ollama\" --api-base \"http://localhost:11434/v1\""
            );
        }

        // Quota exceeded / billing issues
        if error_str.contains("insufficient_quota")
            || error_str.contains("quota")
            || error_str.contains("billing")
            || error_str.contains("exceeded")
        {
            return anyhow!(
                "💳 Quota exceeded or billing issue\n\n\
                 Your OpenAI account has run out of credits or has a billing problem.\n\n\
                 To fix:\n\
                 1. Go to https://platform.openai.com/account/billing\n\
                 2. Add payment method or purchase credits\n\
                 3. Check your usage limits\n\n\
                 Alternative: Use a local model with Ollama (free):\n\
                 • ollama pull llama3.2\n\
                 • rusty-page-indexer auth --api-key \"ollama\" --api-base \"http://localhost:11434/v1\" --model \"llama3.2\""
            );
        }

        // Rate limit
        if error_str.contains("rate_limit") || error_str.contains("429") {
            return anyhow!(
                "⚡ Rate limit exceeded\n\n\
                 You're making too many requests. Please wait a moment and try again.\n\n\
                 Tips:\n\
                 • Wait 30-60 seconds before retrying\n\
                 • Consider upgrading your OpenAI plan for higher limits\n\
                 • Use a local model for unlimited requests: ollama pull llama3.2"
            );
        }

        // Connection refused (Ollama not running)
        if error_str.contains("Connection refused")
            || error_str.contains("connection error")
            || error_str.contains("ECONNREFUSED")
        {
            if let Some(ref url) = self.base_url
                && (url.contains("localhost") || url.contains("127.0.0.1"))
            {
                return anyhow!(
                    "🔌 Cannot connect to local LLM\n\n\
                     Failed to connect to {}.\n\n\
                     Is Ollama running? Start it with:\n\
                     • ollama serve\n\n\
                     Then verify it's working:\n\
                     • curl http://localhost:11434/api/tags",
                    url
                );
            }
            return anyhow!(
                "🔌 Connection failed\n\n\
                 Cannot reach the API server at {}.\n\n\
                 Check:\n\
                 • Your internet connection\n\
                 • The API base URL is correct\n\
                 • Any firewall or proxy settings",
                self.base_url.as_deref().unwrap_or("api.openai.com")
            );
        }

        // Context length exceeded
        if error_str.contains("context_length") || error_str.contains("maximum context") {
            return anyhow!(
                "📏 Context length exceeded\n\n\
                 The document is too large for the model's context window.\n\n\
                 Solutions:\n\
                 • Try a model with larger context (gpt-4-turbo has 128k tokens)\n\
                 • Index smaller documents or split large files"
            );
        }

        // Generic API error - include original message
        anyhow!(
            "❌ API Error\n\n\
             {}\n\n\
             Endpoint: {}\n\
             Model: {}",
            error_str,
            self.base_url.as_deref().unwrap_or("api.openai.com"),
            model
        )
    }
}
