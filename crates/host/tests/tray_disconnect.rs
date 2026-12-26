//! The icon's menu, a click on Disconnect, and the phone's connection: the whole way from the menu to the close frame.
mod common;

use common::{
    DeviceCreds, HostOptions, PrePairedDevice, all_scopes, authenticate_client, start_harness,
};
use deck_host::tray::Signal;
use deck_host::tray::menu::{Device, Menu, ROOT};

#[tokio::test]
async fn a_click_on_disconnect_in_the_menu_closes_the_phone_and_keeps_devices_json() {
    let creds = DeviceCreds::generate();
    let harness = start_harness(HostOptions {
        pre_paired: Some(PrePairedDevice {
            name: "Test Phone".to_string(),
            public_key_der: creds.public_key_der.clone(),
            scopes: all_scopes(),
        }),
        ..HostOptions::default()
    })
    .await;
    let device_id = harness
        .pre_paired
        .as_ref()
        .expect("pre-paired device")
        .device_id
        .clone();
    let mut client = harness.connect().await;
    let auth = authenticate_client(&mut client, &creds, &device_id).await;
    assert!(auth.ok, "auth failed: {}", auth.reason);

    // The menu lists the phone the way the app gives it to the icon, then a click on its Disconnect entry.
    let mut menu = Menu::default();
    menu.set_devices(&[Device {
        id: device_id.clone(),
        name: "Test Phone".to_string(),
    }]);
    // the count, then the device's row, then its Disconnect entry
    let count = menu.children(ROOT)[0];
    let row = menu.children(count)[0];
    let entry = menu.children(row)[0];
    let signal = menu.clicked(entry).expect("the entry asks for something");
    assert_eq!(signal, Signal::Disconnect(device_id.clone()));

    let stored_before =
        std::fs::read(harness.data_dir.path().join("devices.json")).expect("devices file");
    // The app ends the device's connections with the id the signal carries.
    let Signal::Disconnect(asked) = signal else {
        panic!("a Disconnect signal");
    };
    assert!(harness.admin.disconnect(&asked), "the phone was connected");

    client.expect_closed_with(4001).await;
    let stored_after =
        std::fs::read(harness.data_dir.path().join("devices.json")).expect("devices file");
    assert_eq!(stored_before, stored_after, "devices.json is unchanged");
}
