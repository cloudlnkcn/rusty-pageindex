use async_openai::{config::OpenAIConfig, Client};
use anyhow::Result;

#[derive(Clone, Debug)]
pub struct LlmClient {
    client: Client<OpenAIConfig>,
}

impl LlmClient {
    pub fn new(api_key: String, base_url: Option<String>) -> Self {
        let mut config = OpenAIConfig::default().with_api_key(api_key);
        
        if let Some(url) = base_url {
            config = config.with_api_base(url);
        }

        let client = Client::with_config(config);
        Self { client }
    }

    pub async fn query(&self, model: &str, prompt: String) -> Result<String> {
        let request = async_openai::types::chat::CreateChatCompletionRequestArgs::default()
            .model(model)
            .messages([
                async_openai::types::chat::ChatCompletionRequestUserMessageArgs::default()
                    .content(prompt)
                    .build()?
                    .into()
            ])
            .build()?;

        let response = self.client.chat().create(request).await?;
        let content = response.choices.first()
            .and_then(|c| c.message.content.clone())
            .unwrap_or_default();
            
        Ok(content)
    }
}
