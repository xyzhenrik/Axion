use super::*;
use std::sync::mpsc::channel;

fn stream(events: Vec<FetchEvent>) -> (Fetch, Arc<AtomicBool>) {
    let (tx, rx) = channel();
    for e in events {
        tx.send(e).expect("the receiver is alive");
    }
    // The sender stays alive (leaked) so an empty queue times out instead of reading as closed.
    std::mem::forget(tx);
    let cancelled = Arc::new(AtomicBool::new(false));
    (Fetch::new(rx, Arc::clone(&cancelled), Box::new(|| {})), cancelled)
}

#[test]
fn the_head_and_the_body_come_in_order() {
    let (fetch, _) = stream(vec![
        FetchEvent::Head { status: 206, headers: vec![("content-range".into(), "bytes 0-5/6".into())] },
        FetchEvent::Data(b"abc".to_vec()),
        FetchEvent::Data(b"def".to_vec()),
        FetchEvent::Done(Ok(())),
    ]);
    let never = AtomicBool::new(false);
    let (status, headers) = fetch.head(Duration::from_secs(1), &never).expect("a head");
    assert_eq!((status, headers.len()), (206, 1));
    let mut body = FetchBody::new(fetch, Duration::from_secs(1), Arc::new(AtomicBool::new(false)));
    let mut out = String::new();
    body.read_to_string(&mut out).expect("the body");
    assert_eq!(out, "abcdef");
}

#[test]
fn a_failed_request_is_an_error_before_and_during_the_body() {
    let (fetch, _) = stream(vec![FetchEvent::Done(Err("ERR_CONNECTION_REFUSED".into()))]);
    assert_eq!(
        fetch.head(Duration::from_secs(1), &AtomicBool::new(false)),
        Err("ERR_CONNECTION_REFUSED".into())
    );
    let (fetch, _) = stream(vec![
        FetchEvent::Head { status: 200, headers: Vec::new() },
        FetchEvent::Data(b"ab".to_vec()),
        FetchEvent::Done(Err("ERR_CONNECTION_RESET".into())),
    ]);
    let _ = fetch.head(Duration::from_secs(1), &AtomicBool::new(false));
    let mut body = FetchBody::new(fetch, Duration::from_secs(1), Arc::new(AtomicBool::new(false)));
    let mut out = Vec::new();
    assert!(body.read_to_end(&mut out).is_err());
}

#[test]
fn a_silent_host_times_out_and_a_cancel_stops_the_wait() {
    let (fetch, _) = stream(Vec::new());
    assert!(fetch.head(Duration::from_millis(150), &AtomicBool::new(false)).is_err());
    let (fetch, _) = stream(Vec::new());
    let stop = AtomicBool::new(true);
    assert_eq!(fetch.head(Duration::from_secs(5), &stop), Err("cancelled".into()));
    let (fetch, _) = stream(Vec::new());
    let mut body = FetchBody::new(fetch, Duration::from_millis(150), Arc::new(AtomicBool::new(false)));
    let err = body.read(&mut [0u8; 4]).expect_err("times out");
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
}

#[test]
fn dropping_a_fetch_cancels_it_once() {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = Arc::clone(&count);
    let (_tx, rx) = channel();
    let fetch = Fetch::new(
        rx,
        Arc::new(AtomicBool::new(false)),
        Box::new(move || {
            c.fetch_add(1, Ordering::Relaxed);
        }),
    );
    fetch.cancel();
    drop(fetch);
    assert_eq!(count.load(Ordering::Relaxed), 1);
}

#[test]
fn the_user_agent_names_the_engines_version() {
    let ua = browser_user_agent();
    assert!(ua.contains(&format!("Chrome/{}.0.0.0", cef::sys::CHROME_VERSION_MAJOR)), "{ua}");
}
