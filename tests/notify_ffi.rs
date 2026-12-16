//! The `IOKit` glue (`src/notify.rs`) against the real kernel, the test the `asan-notify` step runs
//! under the address sanitizer (`tools/asan_notify.sh`): register the wake notification and one
//! plug-in notification per device, drain each iterator, and sleep on the run loop. A device on
//! the bus is reported as already started; one that is absent is not, and the agent keeps running.
//! `src/notify.rs` is glue (`tools/cov_floors.json`): what proves it is this run, not a fake.

#![cfg(test)]

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use nusb::MaybeFuture;
use webcam_tune::notify;
use webcam_tune::profile::Device;
use webcam_tune::watch::Event;

/// No USB device answers to this vendor id (0xFFFF is reserved by the USB-IF).
const ABSENT: Device = Device {
    vendor_id: 0xFFFF,
    product_id: 0xFFFF,
};

#[test]
fn the_agent_registers_reports_what_is_attached_and_keeps_running() {
    // Any device on the bus makes the drain walk a real service object; a Mac with nothing
    // plugged in still proves the registrations and the empty drain.
    let attached = nusb::list_devices().wait().unwrap().next().map(|d| Device {
        vendor_id: d.vendor_id(),
        product_id: d.product_id(),
    });
    let devices: Vec<Device> = [Some(ABSENT), attached].into_iter().flatten().collect();
    let (events, received) = mpsc::channel();
    let agent = thread::spawn(move || notify::run(devices, events));
    if let Some(device) = attached {
        assert_eq!(
            received.recv_timeout(Duration::from_secs(5)),
            Ok(Event::Started(device))
        );
    }
    // Only the attached device is reported. The absent one was registered first, so its report
    // would have come first; with nothing attached, the wait also covers the registration itself.
    // time-ok: that nothing arrives has no event to wait for.
    let quiet = if attached.is_some() { 100 } else { 500 };
    assert_eq!(
        received.recv_timeout(Duration::from_millis(quiet)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    // `run` returns only on a failed registration; the agent is asleep on its run loop.
    assert!(
        !agent.is_finished(),
        "the agent stopped: {:?}",
        agent.join().unwrap()
    );
    // A second agent in the same process is refused rather than stealing the first's channel.
    let (second, _) = mpsc::channel();
    assert_eq!(
        notify::run(vec![ABSENT], second),
        Err("the agent is already running in this process".to_string())
    );
}
