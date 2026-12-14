use std::collections::BTreeMap;

use aws_config::{BehaviorVersion, Region};
use aws_sdk_dynamodb::types::AttributeValue;
use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::Response;
use base64::Engine;
use serde::Serialize;
use serde_json::{Value, json};

use super::error;

const ACCOUNT_ID: &str = "000000000000";
const DEFAULT_PORT: &str = "9297";
const MAX_TABLES: i32 = 50;
const MAX_ITEMS: i32 = 50;

#[derive(Serialize)]
pub(super) struct EmulatorSnapshot {
    connected: bool,
    endpoint: String,
    account_id: &'static str,
    region: String,
    table_count: usize,
    truncated: bool,
    tables: Vec<TableSummary>,
}

#[derive(Serialize)]
struct TableSummary {
    name: String,
    status: Option<String>,
    item_count: Option<i64>,
    size_bytes: Option<i64>,
}

#[derive(Serialize)]
pub(super) struct TableItems {
    table_name: String,
    count: usize,
    scanned_count: i32,
    has_more: bool,
    items: Vec<BTreeMap<String, Value>>,
}

pub(super) async fn snapshot() -> Result<Json<EmulatorSnapshot>, Response> {
    let endpoint = require_local_emulator()?;
    let client = dynamodb_client(&endpoint).await;

    let output = client
        .list_tables()
        .limit(MAX_TABLES)
        .send()
        .await
        .map_err(|err| request_failed("list DynamoDB tables", &err))?;

    let names = output.table_names();
    let truncated = output.last_evaluated_table_name().is_some();
    let mut tables = Vec::with_capacity(names.len());
    for name in names {
        let table = client
            .describe_table()
            .table_name(name)
            .send()
            .await
            .map_err(|err| request_failed("describe a DynamoDB table", &err))?
            .table()
            .cloned()
            .ok_or_else(|| {
                error(
                    StatusCode::BAD_GATEWAY,
                    "invalid_emulator_response",
                    "AWS Emulator returned a table description without table details.",
                )
            })?;

        tables.push(TableSummary {
            name: name.clone(),
            status: table.table_status().map(|status| format!("{status:?}")),
            item_count: table.item_count(),
            size_bytes: table.table_size_bytes(),
        });
    }

    Ok(Json(EmulatorSnapshot {
        connected: true,
        endpoint,
        account_id: ACCOUNT_ID,
        region: std::env::var("AWS_REGION").unwrap_or_else(|_| "us-west-2".into()),
        table_count: tables.len(),
        truncated,
        tables,
    }))
}

pub(super) async fn items(Path(table_name): Path<String>) -> Result<Json<TableItems>, Response> {
    let endpoint = require_local_emulator()?;
    let client = dynamodb_client(&endpoint).await;
    let output = client
        .scan()
        .table_name(&table_name)
        .limit(MAX_ITEMS)
        .send()
        .await
        .map_err(|err| request_failed("read items from a DynamoDB table", &err))?;

    let items = output
        .items()
        .iter()
        .map(|item| {
            item.iter()
                .map(|(key, value)| (key.clone(), attribute_to_json(value)))
                .collect()
        })
        .collect::<Vec<_>>();

    Ok(Json(TableItems {
        table_name,
        count: items.len(),
        scanned_count: output.scanned_count(),
        has_more: output
            .last_evaluated_key()
            .is_some_and(|last_key| !last_key.is_empty()),
        items,
    }))
}

fn require_local_emulator() -> Result<String, Response> {
    if std::env::var_os("AWS_LAMBDA_RUNTIME_API").is_some() {
        return Err(error(
            StatusCode::NOT_FOUND,
            "not_found",
            "The local emulator inspector is available only in local development.",
        ));
    }

    let port = std::env::var("AWS_EMULATOR_PORT").unwrap_or_else(|_| DEFAULT_PORT.into());
    let configured_endpoint = std::env::var("AWS_ENDPOINT_URL_DYNAMODB").ok();
    local_endpoint(&port, configured_endpoint.as_deref()).ok_or_else(emulator_not_configured)
}

fn local_endpoint(port: &str, configured_endpoint: Option<&str>) -> Option<String> {
    let port = port.parse::<u16>().ok().filter(|port| *port != 0)?;
    let endpoint = format!("https://127.0.0.1:{port}");
    (configured_endpoint == Some(endpoint.as_str())).then_some(endpoint)
}

async fn dynamodb_client(endpoint: &str) -> aws_sdk_dynamodb::Client {
    let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-west-2".into());
    let shared_config = aws_config::defaults(BehaviorVersion::latest())
        .region(Region::new(region))
        .load()
        .await;
    let config = aws_sdk_dynamodb::config::Builder::from(&shared_config)
        .endpoint_url(endpoint)
        .build();
    aws_sdk_dynamodb::Client::from_conf(config)
}

fn attribute_to_json(value: &AttributeValue) -> Value {
    if let Ok(value) = value.as_s() {
        return Value::String(value.clone());
    }
    if let Ok(value) = value.as_n() {
        return Value::String(value.clone());
    }
    if let Ok(value) = value.as_bool() {
        return Value::Bool(*value);
    }
    if let Ok(value) = value.as_null() {
        return if *value {
            Value::Null
        } else {
            Value::Bool(false)
        };
    }
    if let Ok(value) = value.as_b() {
        return json!({ "$binary": base64::engine::general_purpose::STANDARD.encode(value.as_ref()) });
    }
    if let Ok(values) = value.as_ss() {
        return json!(values);
    }
    if let Ok(values) = value.as_ns() {
        return json!(values);
    }
    if let Ok(values) = value.as_bs() {
        let binary = values
            .iter()
            .map(|value| base64::engine::general_purpose::STANDARD.encode(value.as_ref()))
            .collect::<Vec<_>>();
        return json!({ "$binarySet": binary });
    }
    if let Ok(values) = value.as_l() {
        return Value::Array(values.iter().map(attribute_to_json).collect());
    }
    if let Ok(values) = value.as_m() {
        return Value::Object(
            values
                .iter()
                .map(|(key, value)| (key.clone(), attribute_to_json(value)))
                .collect(),
        );
    }
    Value::String("<unknown DynamoDB attribute>".into())
}

fn emulator_not_configured() -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "emulator_not_configured",
        "Start AWS Emulator and run the API through scripts/with-local-aws.sh.",
    )
}

fn request_failed(action: &str, err: &dyn std::error::Error) -> Response {
    eprintln!("AWS Emulator: could not {action}: {err}");
    error(
        StatusCode::BAD_GATEWAY,
        "emulator_request_failed",
        "AWS Emulator did not complete the read request. Check that it is running and supports this operation.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_values_become_json_without_losing_dynamo_number_precision() {
        let value = AttributeValue::M(
            BTreeMap::from([
                ("count".into(), AttributeValue::N("9007199254740993".into())),
                ("enabled".into(), AttributeValue::Bool(true)),
                (
                    "tags".into(),
                    AttributeValue::L(vec![AttributeValue::S("local".into())]),
                ),
            ])
            .into_iter()
            .collect(),
        );

        assert_eq!(
            attribute_to_json(&value),
            json!({
                "count": "9007199254740993",
                "enabled": true,
                "tags": ["local"],
            })
        );
    }

    #[test]
    fn local_emulator_endpoint_is_pinned_to_loopback() {
        assert_eq!(
            local_endpoint("9297", Some("https://127.0.0.1:9297")),
            Some("https://127.0.0.1:9297".into())
        );
        assert_eq!(local_endpoint("9297", Some("https://example.com")), None);
        assert_eq!(local_endpoint("0", Some("https://127.0.0.1:0")), None);
        assert_eq!(local_endpoint("not-a-port", None), None);
    }
}
