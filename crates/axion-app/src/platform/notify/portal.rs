//! `org.freedesktop.portal.Notification`, used inside a Flatpak (no direct access to the
//! notification server there). The portal has no "closed" signal and names notifications by
//! strings of our own: sending an id again replaces it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axion_config::SystemNotifications;
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedValue, Value};

use super::{
    DEFAULT_ACTION, Delivery, Message, Outbox, Signal, Table, URGENCY_LOW, delivery, lock, session_bus,
};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Notification";

pub(super) struct Portal {
    connection: Connection,
    table: Arc<Mutex<Table<String>>>,
    sent: u64,
}

impl Portal {
    pub(super) fn open(outbox: &Outbox) -> zbus::Result<Self> {
        let connection = session_bus()?;
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(INTERFACE)?
            .path(PATH)?
            .build();
        let signals = MessageIterator::for_match_rule(rule, &connection, Some(64))?;
        let table: Arc<Mutex<Table<String>>> = Arc::default();
        let (shared, outbox) = (Arc::clone(&table), outbox.clone());
        std::thread::Builder::new().name("notify-listen".into()).spawn(move || {
            for message in signals {
                let Ok(message) = message else { break };
                if message.header().member().is_none_or(|m| m.as_str() != "ActionInvoked") {
                    continue;
                }
                let Ok((id, action, parameter)) =
                    message.body().deserialize::<(String, String, Vec<OwnedValue>)>()
                else {
                    continue;
                };
                let mut table = lock(&shared);
                if let Some(token) = activation_token(&parameter) {
                    table.signal(Signal::Token(id.clone(), token));
                }
                if let Some(event) = table.signal(Signal::Action(id, action)) {
                    outbox.send(event);
                }
            }
        })?;
        Ok(Self { connection, table, sent: 0 })
    }

    pub(super) fn show(&mut self, message: &Message, mode: SystemNotifications) -> zbus::Result<bool> {
        // The portal always has buttons.
        let capabilities = ["actions".to_owned()];
        if delivery(mode, Some(&capabilities), message.needs_action) == Delivery::Window {
            return Ok(false);
        }
        self.sent += 1;
        let id = message.slot.clone().unwrap_or_else(|| format!("{}-{}", std::process::id(), self.sent));
        let mut note: HashMap<&str, Value<'_>> = HashMap::new();
        note.insert("title", Value::from(message.summary.as_str()));
        note.insert("body", Value::from(message.body.as_str()));
        let priority = if message.urgency == URGENCY_LOW { "low" } else { "normal" };
        note.insert("priority", Value::from(priority));
        note.insert("default-action", Value::from(DEFAULT_ACTION));
        let buttons: Vec<HashMap<&str, Value<'_>>> = message
            .actions
            .iter()
            .map(|(key, label)| {
                HashMap::from([("label", Value::from(label.as_str())), ("action", Value::from(*key))])
            })
            .collect();
        if !buttons.is_empty() {
            note.insert("buttons", Value::from(buttons));
        }
        let mut table = lock(&self.table);
        self.connection.call_method(
            Some(SERVICE),
            PATH,
            Some(INTERFACE),
            "AddNotification",
            &(id.as_str(), note),
        )?;
        table.register(id, message.intent.clone(), message.slot.clone());
        Ok(true)
    }
}

/// The token in the platform data (`a{sv}`) that version 2 of the portal puts in the signal's
/// parameter.
fn activation_token(parameter: &[OwnedValue]) -> Option<String> {
    parameter.iter().find_map(|value| {
        let mut dict: HashMap<String, OwnedValue> = value.try_clone().ok()?.try_into().ok()?;
        String::try_from(dict.remove("activation-token")?).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_activation_token_is_read_from_the_platform_data() {
        let data = HashMap::from([("activation-token", Value::from("abc"))]);
        let parameter = vec![OwnedValue::try_from(Value::from(data)).expect("value")];
        assert_eq!(activation_token(&parameter).as_deref(), Some("abc"));
        assert_eq!(activation_token(&[]), None);
    }
}
