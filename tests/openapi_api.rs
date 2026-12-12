mod common;

use common::harness;

#[tokio::test]
async fn public_document_and_swagger_ui_are_available() {
    let h = harness();
    let response = h.get_with("/openapi/v1.0.json", None).await;
    assert_eq!(response.status, 200, "{}", response.body);
    let document = response.json();
    let reference: serde_json::Value = serde_json::from_str(include_str!("../docs/legacy-dotnet/openapi/rag-api.v1.json")).unwrap();
    assert_eq!(document["paths"], reference["paths"]);
    assert_eq!(document["components"], reference["components"]);
    assert_eq!(document["info"]["version"], "1.0");

    let ui = h.get_with("/swagger/", None).await;
    assert_eq!(ui.status, 200);
    assert!(ui.body.contains("swagger-initializer.js"));
    let initializer = h.get_with("/swagger/swagger-initializer.js", None).await;
    assert_eq!(initializer.status, 200);
    assert!(initializer.body.contains("/openapi/v1.0.json"));
}
