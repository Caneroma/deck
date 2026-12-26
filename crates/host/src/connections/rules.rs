//! The rules of the connections, pure: what a switch does to the devices that get the
//! alerts, what a device's place in a list is, and what a removed device leaves behind.

use super::{Connection, Connections};

/// Switches a connection on or off. Switching it on takes the devices known now; a
/// connection that is on already keeps its list. Switching it off keeps the list as it
/// is, and the next switching on takes the devices known then.
pub fn switch(connection: &mut Connection, on: bool, known: &[String]) {
    if on && !connection.on {
        connection.devices = unique(known);
    }
    connection.on = on;
}

/// Puts a known device in the connection's list, or takes it out. A device that is not
/// known is never put in: nothing happens to the list then.
pub fn set_device(connection: &mut Connection, device: &str, shown: bool, known: &[String]) {
    if shown {
        if known.iter().any(|d| d == device) && !connection.devices.iter().any(|d| d == device) {
            connection.devices.push(device.to_string());
        }
    } else {
        connection.devices.retain(|d| d != device);
    }
}

/// A removed device leaves every list of every connection.
pub fn forget_device(connections: &mut Connections, device: &str) {
    for (_, connection) in connections.iter_mut() {
        connection.devices.retain(|d| d != device);
    }
}

/// The devices without a repeat, in the order they are given.
fn unique(devices: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(devices.len());
    for device in devices {
        if !kept.contains(device) {
            kept.push(device.clone());
        }
    }
    kept
}
