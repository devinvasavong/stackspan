use lambda_http::{Body, Error, Request, Response, run, service_fn};

async fn handler(request: Request) -> Result<Response<Body>, Error> {
    let response = match (request.method().as_str(), request.uri().path()) {
        ("GET", "/health") => Response::builder()
            .status(200)
            .header("content-type", "application/json")
            .body(Body::Text(
                r#"{"status":"ok","service":"intent-api"}"#.to_owned(),
            ))?,
        _ => Response::builder()
            .status(404)
            .header("content-type", "application/json")
            .body(Body::Text(r#"{"error":"not_found"}"#.to_owned()))?,
    };

    Ok(response)
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    run(service_fn(handler)).await
}
