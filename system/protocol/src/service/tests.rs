use std::sync::mpsc;
use std::thread;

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
