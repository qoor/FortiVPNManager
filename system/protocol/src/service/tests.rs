use std::sync::mpsc;
use std::thread;

use fvm_common_base::protocol::encoding::{decode, encode};

use super::*;

#[test]
fn a_message_put_in_arrives_in_the_queue() {
    let (sender, queue) = mpsc::channel();
    ServiceClient::new(sender).push(ServiceMessage::StopRequested);
    assert!(matches!(
        queue.try_recv().unwrap(),
        ServiceMessage::StopRequested
    ));
}

#[test]
fn messages_arrive_in_the_order_they_were_put_in() {
    let (sender, queue) = mpsc::channel();
    let client = ServiceClient::new(sender);
    client.push(ServiceMessage::LeftoverCheckFinished);
    client.push(ServiceMessage::StopRequested);
    client.push(ServiceMessage::LeftoverCheckFinished);
    assert!(matches!(
        queue.try_recv().unwrap(),
        ServiceMessage::LeftoverCheckFinished
    ));
    assert!(matches!(
        queue.try_recv().unwrap(),
        ServiceMessage::StopRequested
    ));
    assert!(matches!(
        queue.try_recv().unwrap(),
        ServiceMessage::LeftoverCheckFinished
    ));
}

#[test]
fn messages_put_in_from_several_threads_all_arrive() {
    let (sender, queue) = mpsc::channel();
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let client = ServiceClient::new(sender.clone());
            thread::spawn(move || {
                for _ in 0..100 {
                    client.push(ServiceMessage::StopRequested);
                }
            })
        })
        .collect();
    drop(sender);
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(queue.iter().count(), 400);
}

#[test]
#[should_panic(expected = "the main service outlives its features")]
fn a_message_put_in_after_the_queue_is_gone_stops_the_helper() {
    let (sender, queue) = mpsc::channel();
    drop(queue);
    ServiceClient::new(sender).push(ServiceMessage::StopRequested);
}

fn route(destination: &str, router: &str) -> String {
    let (address, prefix_length) = destination.split_once('/').unwrap();
    format!(
        r#"{{"destination":{{"address":"{address}","prefix_length":{prefix_length}}},"router":"{router}","device":"en0"}}"#
    )
}

#[test]
fn the_exception_routes_are_read_as_they_were_written() {
    let record = ExceptionRoutesRecord {
        routes: vec![ExceptionRoute {
            destination: Ipv4Network::new(Ipv4Addr::new(10, 30, 170, 0), 24).unwrap(),
            router: Ipv4Addr::new(10, 71, 161, 254),
            device: "en0".to_owned(),
        }],
        unreadable: 0,
    };
    let written = encode(&record);
    assert_eq!(
        String::from_utf8(written.clone()).unwrap(),
        format!(
            r#"{{"routes":[{}]}}"#,
            route("10.30.170.0/24", "10.71.161.254")
        )
    );
    let read: ExceptionRoutesRecord = decode(&written).unwrap();
    assert_eq!(read.routes, record.routes);
    assert_eq!(read.unreadable, 0);
}

#[test]
fn an_exception_route_that_cannot_be_read_leaves_the_others() {
    let written = format!(
        r#"{{"routes":[{},{},7,{},{}]}}"#,
        route("10.30.161.16/32", "10.71.161.254"),
        route("10.30.170.0/24", "10.71.161.999"),
        route("10.30.171.0/33", "10.71.161.254"),
        route("10.30.172.0/24", "10.71.161.254"),
    );
    let read: ExceptionRoutesRecord = decode(written.as_bytes()).unwrap();
    let destinations: Vec<String> = read
        .routes
        .iter()
        .map(|route| route.destination.to_string())
        .collect();
    assert_eq!(destinations, ["10.30.161.16/32", "10.30.172.0/24"]);
    assert_eq!(read.unreadable, 3);

    let read: ExceptionRoutesRecord = decode(br#"{"later":1}"#).unwrap();
    assert_eq!(read.routes, Vec::new());
    assert_eq!(read.unreadable, 0);
    assert!(decode::<ExceptionRoutesRecord>(br#"{"routes":7}"#).is_err());
}
