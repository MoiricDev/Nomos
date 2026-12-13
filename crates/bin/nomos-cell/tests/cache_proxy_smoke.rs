//! Verifier smoke test for `nomos-cell` `[::1]:0` HTTP binary-cache proxy.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use nomos_app::offload::CacheProxyService;
use nomos_cell::cache_proxy::serve_cache_proxy;
use nomos_cloud::{CloudError, CloudResult, ObjectKey, ObjectMeta, ObjectStore, PrefixSummary};
use nomos_core::nix::store_path::StorePathBasename;
use nomos_core::offload::nar::{NarCompression, NarInfoRecord};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
struct InMemoryObjectStore {
    objects: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl InMemoryObjectStore {
    fn insert(&self, key: &str, bytes: Vec<u8>) {
        self.objects.lock().unwrap().insert(key.to_owned(), bytes);
    }
}

impl ObjectStore for InMemoryObjectStore {
    fn put_object<'a>(
        &'a self,
        key: &'a ObjectKey,
        body: &'a [u8],
        content_type: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<ObjectMeta>> + Send + 'a>> {
        Box::pin(async move {
            self.objects
                .lock()
                .unwrap()
                .insert(key.name.clone(), body.to_vec());
            Ok(ObjectMeta {
                key: key.clone(),
                size_bytes: body.len() as u64,
                generation: Some("1".to_owned()),
                content_type: Some(content_type.to_owned()),
            })
        })
    }

    fn get_object<'a>(
        &'a self,
        key: &'a ObjectKey,
    ) -> Pin<Box<dyn Future<Output = CloudResult<Vec<u8>>> + Send + 'a>> {
        Box::pin(async move {
            self.objects
                .lock()
                .unwrap()
                .get(&key.name)
                .cloned()
                .ok_or_else(|| CloudError::Http(format!("404 not found: {}", key.name)))
        })
    }

    fn list_prefix_bytes<'a>(
        &'a self,
        bucket: &'a str,
        prefix: &'a str,
        _page_token: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = CloudResult<PrefixSummary>> + Send + 'a>> {
        Box::pin(async move {
            Ok(PrefixSummary {
                bucket: bucket.to_owned(),
                prefix: prefix.to_owned(),
                object_count: 0,
                total_bytes: 0,
                next_page_token: None,
            })
        })
    }

    fn delete_object<'a>(
        &'a self,
        key: &'a ObjectKey,
    ) -> Pin<Box<dyn Future<Output = CloudResult<()>> + Send + 'a>> {
        Box::pin(async move {
            self.objects.lock().unwrap().remove(&key.name);
            Ok(())
        })
    }
}

#[derive(Clone)]
struct SharedStore(Arc<InMemoryObjectStore>);

impl ObjectStore for SharedStore {
    fn put_object<'a>(
        &'a self,
        key: &'a ObjectKey,
        body: &'a [u8],
        content_type: &'a str,
    ) -> Pin<Box<dyn Future<Output = CloudResult<ObjectMeta>> + Send + 'a>> {
        self.0.put_object(key, body, content_type)
    }

    fn get_object<'a>(
        &'a self,
        key: &'a ObjectKey,
    ) -> Pin<Box<dyn Future<Output = CloudResult<Vec<u8>>> + Send + 'a>> {
        self.0.get_object(key)
    }

    fn list_prefix_bytes<'a>(
        &'a self,
        bucket: &'a str,
        prefix: &'a str,
        page_token: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = CloudResult<PrefixSummary>> + Send + 'a>> {
        self.0.list_prefix_bytes(bucket, prefix, page_token)
    }

    fn delete_object<'a>(
        &'a self,
        key: &'a ObjectKey,
    ) -> Pin<Box<dyn Future<Output = CloudResult<()>> + Send + 'a>> {
        self.0.delete_object(key)
    }
}

async fn http_get(addr: std::net::SocketAddr, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect proxy");
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.expect("write req");
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.expect("read resp");
    let text = String::from_utf8_lossy(&buf).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").expect("http response split");
    let status_line = head.lines().next().expect("status line");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse::<u16>()
        .expect("u16 status");
    (status, body.to_owned())
}

#[tokio::test]
async fn cache_proxy_serves_valid_entries_and_rejects_bad_paths_and_oversized_objects() {
    let backing = Arc::new(InMemoryObjectStore::default());
    let hash_32 = "00000000000000000000000000000000";
    let nar_file = "0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73.nar";
    let oversized_file = "1mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73.nar";
    let nar_payload = b"synthetic-nar-bytes".to_vec();

    let store_path = StorePathBasename::new(&format!("{hash_32}-hello-1.0")).unwrap();
    let digest = "sha256:0mdqa9w1p6cmli6976v4wi0sw9r4p5prkj7lzfd1877wk11c9c73".to_owned();
    let narinfo = NarInfoRecord {
        store_path: store_path.clone(),
        url: format!("nar/{nar_file}"),
        compression: NarCompression::None,
        file_hash: digest.clone(),
        file_size: nar_payload.len() as u64,
        nar_hash: digest,
        nar_size: nar_payload.len() as u64,
        references: vec![store_path],
        deriver: None,
        sigs: vec!["example-cache-1:AAAA".to_owned()],
    }
    .render();

    backing.insert(
        &format!("nix/{hash_32}.narinfo"),
        narinfo.as_bytes().to_vec(),
    );
    backing.insert(&format!("nix/nar/{nar_file}"), nar_payload.clone());
    backing.insert(&format!("nix/nar/{oversized_file}"), vec![b'x'; 1024]);

    let service = Arc::new(
        CacheProxyService::with_max_bytes(SharedStore(backing), "sample-offload-cache", "nix", 512)
            .expect("build service"),
    );

    let listener = TcpListener::bind("[::1]:0").await.expect("bind [::1]:0");
    let addr = listener.local_addr().expect("local addr");
    let server = tokio::spawn(async move {
        let _ = serve_cache_proxy(listener, service).await;
    });

    // 1. /nix-cache-info
    let (status, body) = http_get(addr, "/nix-cache-info").await;
    assert_eq!(status, 200);
    assert!(body.contains("StoreDir: /nix/store"));
    assert!(body.contains("WantMassQuery: 1"));

    // 2. Valid .narinfo
    let (status, body) = http_get(addr, &format!("/{hash_32}.narinfo")).await;
    assert_eq!(status, 200);
    assert_eq!(body, narinfo);

    // 3. Valid .nar
    let (status, body) = http_get(addr, &format!("/nar/{nar_file}")).await;
    assert_eq!(status, 200);
    assert_eq!(body.as_bytes(), nar_payload.as_slice());

    // 4. Invalid hash / traversal rejected with 400 or 404
    let (status, _) = http_get(addr, "/bad-hash.narinfo").await;
    assert_eq!(status, 400);
    let (status, _) = http_get(addr, "/nar/..%2fsecret.nar").await;
    assert!(status == 400 || status == 404);
    let (status, _) = http_get(addr, "/00000000000000000000000000000001.narinfo").await;
    assert_eq!(status, 404);

    // 5. Oversized object (> max_bytes = 512) rejected with 413
    let (status, _) = http_get(addr, &format!("/nar/{oversized_file}")).await;
    assert_eq!(status, 413);

    server.abort();
}
