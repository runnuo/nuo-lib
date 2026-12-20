#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use nuo_model_wire::adapters::OpenAiChatCompletionsProvider;
use nuo_protocol::{Message, ModelRequest, Provider, Role};

#[tokio::test]
async fn chat_round_trips_through_the_provider_contract_and_http() {
    let mut server = mockito::Server::new_async().await;
    let endpoint=server.mock("POST","/v1/chat/completions")
        .match_header("authorization","Bearer synthetic-key")
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "model":"local-model","messages":[{"role":"user","content":"hello"}]
        })))
        .with_header("content-type","application/json")
        .with_body(r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"ack"},"finish_reason":"stop"}]}"#)
        .create_async().await;
    let client = OpenAiChatCompletionsProvider::with_base_url(
        "synthetic-key".into(),
        "local-model".into(),
        &format!("{}/v1/chat/completions", server.url()),
    );
    let provider: &dyn Provider = &client;
    let response = provider
        .chat(&ModelRequest::new(vec![Message::new(Role::User, "hello")]))
        .await
        .unwrap();
    endpoint.assert_async().await;
    assert_eq!(response.message.role, Role::Assistant);
    assert_eq!(response.message.content, "ack");
}
