//! The camera glue against the real camera: open it, read every control it answers, write each
//! value back unchanged and read it again. `src/camera.rs` is glue (`tools/cov_floors.json`): no
//! fake can tell whether the UVC request it builds is the one the Kiyo Pro answers, so this is its
//! evidence, run by hand with the camera attached:
//!
//! ```text
//! cargo test --test live_camera -- --ignored
//! ```
//!
//! It writes only the value it just read, so the camera ends as it began.

#![cfg(test)]

use std::time::Duration;

use webcam_tune::camera::{Uvc, UvcCamera};
use webcam_tune::controls::CONTROLS;
use webcam_tune::profile::Profile;

const SHIPPED: &str = include_str!("../profiles/kiyo-pro.toml");

#[test]
#[ignore = "needs the shipped profile's camera (Razer Kiyo Pro) attached"]
fn round_trip() {
    let device = Profile::parse(SHIPPED).unwrap().device;
    assert!(
        UvcCamera::present(device),
        "no {:04x}:{:04x} on the bus: attach the camera to run this",
        device.vendor_id,
        device.product_id
    );
    let camera = UvcCamera::open(device, Duration::from_secs(1)).unwrap();
    let mut read = 0;
    for control in &CONTROLS {
        // A control the camera does not implement answers with a stall; the profile leaves it out.
        let Ok(before) = camera.read(control) else {
            continue;
        };
        read += 1;
        // A manual value is refused while its auto mode is on (the trait's contract): only a
        // value the camera accepted must read back the same.
        if camera.write(control, before).is_ok() {
            assert_eq!(camera.read(control).unwrap(), before, "{}", control.name);
        }
    }
    assert!(
        read > 0,
        "the camera answered no control: the units are wrong"
    );
}
