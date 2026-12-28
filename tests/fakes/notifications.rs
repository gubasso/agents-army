//! The server of notifications against the desktop standard.

use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::Pin;

use zbus::connection::Builder;
use zbus::export::futures_core::Stream;
use zbus::{Proxy, Variant, block_on};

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
