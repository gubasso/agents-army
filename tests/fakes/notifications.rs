//! The server of notifications against the desktop standard.

use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::Pin;
use std::thread;

use zbus::connection::Builder;
use zbus::export::futures_core::Stream;
use zbus::message::Type;
use zbus::{MessageStream, Proxy, Variant, block_on};

use crate::support::World;

#[test]
fn a_notification_shows_is_replaced_and_goes_away() {
    let world = World::before_setup();
    let notifications = world.notifications();
    let address = world.env()["DBUS_SESSION_BUS_ADDRESS"].clone();
    let client = block_on(Builder::address(address.as_str()).build()).unwrap();
    let name = "org.freedesktop.Notifications";
    let path = "/org/freedesktop/Notifications";
    let server = block_on(Proxy::new(&client, name, path, name)).unwrap();
    let notify = |replaces: u32, text: &str| -> u32 {
        let hints: HashMap<&str, Variant> = HashMap::new();
        let buttons = vec!["open", "Open the dashboard"];
        let words = (
            "program",
            replaces,
            "",
            "3 items wait",
            text,
            buttons,
            hints,
            0,
        );
        block_on(server.call("Notify", &words)).unwrap()
    };

    let first = notify(0, "one");
    assert_eq!(notify(first, "two"), first);
    let shown = notifications.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(
        (shown[0].title.as_str(), shown[0].text.as_str()),
        ("3 items wait", "two")
    );
    assert_eq!(shown[0].buttons[0].1, "Open the dashboard");

    let mut pressed = block_on(server.receive_signal("ActionInvoked")).unwrap();
    notifications.press(first, "open");
    let next = poll_fn(|context| Pin::new(&mut pressed).poll_next(context));
    let signal = block_on(next).unwrap();
    let (id, key): (u32, String) = signal.body().deserialize().unwrap();
    assert_eq!((id, key.as_str()), (first, "open"));

    let () = block_on(server.call("CloseNotification", &(first))).unwrap();
    assert!(notifications.shown().is_empty());
}

#[test]
fn a_button_is_pressed_after_the_program_knows_the_id() {
    let world = World::before_setup();
    let notifications = world.notifications();
    let address = world.env()["DBUS_SESSION_BUS_ADDRESS"].clone();
    let client = block_on(Builder::address(address.as_str()).build()).unwrap();
    let name = "org.freedesktop.Notifications";
    let path = "/org/freedesktop/Notifications";
    let server = block_on(Proxy::new(&client, name, path, name)).unwrap();
    let _pressed = block_on(server.receive_signal("ActionInvoked")).unwrap();
    let mut messages = MessageStream::from(&client);
    for round in 0..20 {
        let ask = server.clone();
        let program = thread::spawn(move || {
            let hints: HashMap<&str, Variant> = HashMap::new();
            let buttons = vec!["open", "Open the dashboard"];
            let words = ("agents-army", 0_u32, "", "One", "", buttons, hints, -1);
            block_on(ask.call::<_, _, u32>("Notify", &words)).unwrap()
        });
        // The test looks without a pause, so it presses at once.
        let id = loop {
            if let Some(shown) = notifications.shown().get(round) {
                break shown.id;
            }
        };
        notifications.press(id, "open");
        assert_eq!(program.join().unwrap(), id);
        for expected in [Type::MethodReturn, Type::Signal] {
            let next = poll_fn(|context| Pin::new(&mut messages).poll_next(context));
            let message = block_on(next).unwrap().unwrap();
            assert_eq!(message.message_type(), expected, "in the round {round}");
        }
    }
}
