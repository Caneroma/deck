mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{
    DeviceCreds, HostOptions, PrePairedDevice, all_scopes, authenticate_client, start_harness,
};

/// Panics anywhere in this test binary, counted from the moment the test
/// installs its hook. A connection task that panics on a clean close reports
/// here, even though the server keeps running.
static PANICS: AtomicUsize = AtomicUsize::new(0);

#[tokio::test]
async fn clean_disconnect_ends_the_connection_task_without_a_panic() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        PANICS.fetch_add(1, Ordering::SeqCst);
        previous(info);
    }));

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
    wait_until("the signed-in device to count as connected", || {
        harness.admin.connected_device_ids() == vec![device_id.clone()]
    })
    .await;

    client.send_close().await;
    client.expect_closed().await;

    // The connection is over once its device no longer counts as connected.
    wait_until("the closed connection to stop counting", || {
        harness.admin.connected_device_ids().is_empty()
    })
    .await;

    assert_eq!(
        PANICS.load(Ordering::SeqCst),
        0,
        "a clean disconnect must not panic the connection task"
    );
}

#[tokio::test]
async fn disconnect_closes_with_4001_and_keeps_the_device_paired() {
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
    wait_until("the signed-in device to count as connected", || {
        harness.admin.connected_device_ids() == vec![device_id.clone()]
    })
    .await;

    assert!(
        harness.admin.disconnect(&device_id),
        "a connection was open"
    );
    client.expect_closed_with(4001).await;
    wait_until("the disconnected connection to stop counting", || {
        harness.admin.connected_device_ids().is_empty()
    })
    .await;

    // Nothing is removed: the file still has the device, and it may sign in again.
    let stored = std::fs::read_to_string(harness.data_dir.path().join("devices.json"))
        .expect("devices file");
    assert!(stored.contains(&device_id), "the device stays paired");
    let mut again = harness.connect().await;
    let auth = authenticate_client(&mut again, &creds, &device_id).await;
    assert!(
        auth.ok,
        "a disconnected device may connect again: {}",
        auth.reason
    );

    assert!(
        !harness.admin.disconnect("no-such-device"),
        "no connection of an unknown device"
    );
}

async fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !condition() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
