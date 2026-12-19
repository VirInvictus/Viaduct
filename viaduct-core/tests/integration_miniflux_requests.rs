//! What the Miniflux client sends, checked against a one-shot loopback
//! server. Synthetic credentials only.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use url::Url;
use viaduct_core::network::miniflux::{MinifluxAPICaller, MinifluxCredentials};

/// Serve one request with `body` and hand back its lower-cased headers.
async fn one_shot(body: &'static str) -> (Url, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(&mut socket);
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                break;
            }
            headers.push_str(&line.to_ascii_lowercase());
        }
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        socket.write_all(reply.as_bytes()).await.unwrap();
        headers
    });
    (url, task)
}

fn api_token() -> MinifluxCredentials {
    MinifluxCredentials::ApiToken {
        username: "reader".into(),
        token: "synthetic-token".into(),
    }
}

#[tokio::test]
async fn api_token_goes_in_x_auth_token() {
    let (url, server) = one_shot(r#"{"id":1,"feed_id":5,"starred":true}"#).await;
    MinifluxAPICaller::new()
        .retrieve_entry(&url, &api_token(), 1)
        .await
        .unwrap()
        .unwrap();
    let headers = server.await.unwrap();
    assert!(
        headers.contains("x-auth-token: synthetic-token"),
        "{headers}"
    );
    assert!(!headers.contains("authorization:"), "{headers}");
}
