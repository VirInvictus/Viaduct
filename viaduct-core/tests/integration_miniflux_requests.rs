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

#[test]
fn debug_output_hides_the_secret() {
    let token = format!("{:?}", api_token());
    assert!(!token.contains("synthetic-token"), "{token}");
    let basic = format!(
        "{:?}",
        MinifluxCredentials::Basic {
            username: "reader".into(),
            password: "synthetic-password".into(),
        }
    );
    assert!(!basic.contains("synthetic-password"), "{basic}");
}

#[tokio::test]
async fn token_is_not_sent_to_another_host_on_redirect() {
    // The second server stands in for another host (another port is
    // another origin); the redirect must not take the token there.
    let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let other_addr = other.local_addr().unwrap();
    let other_task = tokio::spawn(async move {
        tokio::time::timeout(std::time::Duration::from_millis(800), other.accept())
            .await
            .is_ok()
    });

    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}/", first.local_addr().unwrap())).unwrap();
    let first_task = tokio::spawn(async move {
        let (mut socket, _) = first.accept().await.unwrap();
        let mut reader = BufReader::new(&mut socket);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
        let reply = format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{other_addr}/v1/entries/1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        socket.write_all(reply.as_bytes()).await.unwrap();
    });

    let result = MinifluxAPICaller::new()
        .retrieve_entry(&url, &api_token(), 1)
        .await;
    first_task.await.unwrap();
    let other_contacted = other_task.await.unwrap();
    assert!(!other_contacted, "the redirect reached the other host");
    assert!(!matches!(result, Ok(Some(_))));
}

fn basic() -> MinifluxCredentials {
    MinifluxCredentials::Basic {
        username: "reader".into(),
        password: "synthetic-password".into(),
    }
}

#[tokio::test]
async fn unknown_bookmark_state_is_kept_for_a_retry() {
    // An older server's entry that carries no `starred` field: nothing is
    // toggled and the entry comes back as unconfirmed.
    let (url, server) = one_shot(r#"{"id":1,"feed_id":5}"#).await;
    let unconfirmed = MinifluxAPICaller::new()
        .update_entries_starred(&url, &basic(), &[1], true, false)
        .await
        .unwrap();
    server.await.unwrap();
    assert_eq!(unconfirmed, vec![1]);
}

#[tokio::test]
async fn bookmark_already_in_place_is_confirmed() {
    let (url, server) = one_shot(r#"{"id":1,"feed_id":5,"starred":true}"#).await;
    let unconfirmed = MinifluxAPICaller::new()
        .update_entries_starred(&url, &basic(), &[1], true, false)
        .await
        .unwrap();
    server.await.unwrap();
    assert!(unconfirmed.is_empty());
}
