//! The capped body reader reports truncation only for bytes past the cap,
//! and sizes its buffer from the response. Loopback only.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use viaduct_core::network::http::{build_default_client, read_body_capped};

/// Serve one response whose body arrives in the given pieces.
async fn serve(pieces: Vec<&'static str>, announce_length: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(&mut socket);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                break;
            }
        }
        let total: usize = pieces.iter().map(|p| p.len()).sum();
        let head = if announce_length {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n")
        } else {
            "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_string()
        };
        socket.write_all(head.as_bytes()).await.unwrap();
        for piece in pieces {
            socket.write_all(piece.as_bytes()).await.unwrap();
            socket.flush().await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    });
    url
}

async fn read(pieces: Vec<&'static str>, announce: bool, cap: usize) -> (Vec<u8>, bool) {
    let url = serve(pieces, announce).await;
    let response = build_default_client()
        .unwrap()
        .get(url)
        .send()
        .await
        .unwrap();
    read_body_capped(response, cap).await.unwrap()
}

#[tokio::test]
async fn truncation_is_only_for_bytes_past_the_cap() {
    assert_eq!(read(vec![""], true, 5).await, (Vec::new(), false));
    assert_eq!(read(vec!["123"], true, 5).await, (b"123".to_vec(), false));
    assert_eq!(
        read(vec!["12345"], true, 5).await,
        (b"12345".to_vec(), false)
    );
    assert_eq!(
        read(vec!["123", "45"], false, 5).await,
        (b"12345".to_vec(), false)
    );
    assert_eq!(
        read(vec!["123456"], true, 5).await,
        (b"12345".to_vec(), true)
    );
    assert_eq!(
        read(vec!["12345", "6"], false, 5).await,
        (b"12345".to_vec(), true)
    );
}

#[tokio::test]
async fn a_small_response_gets_a_small_buffer() {
    let url = serve(vec!["12345"], true).await;
    let response = build_default_client()
        .unwrap()
        .get(url)
        .send()
        .await
        .unwrap();
    let (bytes, _) = read_body_capped(response, 1024 * 1024).await.unwrap();
    assert!(bytes.capacity() < 1024, "reserved {}", bytes.capacity());
}
