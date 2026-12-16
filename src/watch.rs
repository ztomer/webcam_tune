//! Re-apply the profile when the camera arrives and when the Mac wakes, and do nothing otherwise.
//!
//! Both sources are kernel notifications on one run loop (src/notify.rs), so the process sleeps
//! between them. Events arrive in bursts (a wake often re-enumerates the camera too), so they are
//! coalesced over the config's settle window and applied once.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::profile::Device;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The camera was already attached when the agent started.
    Started(Device),
    Plugged(Device),
    Woke,
}

impl Event {
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Started(_) => "agent started",
            Self::Plugged(_) => "camera plugged in",
            Self::Woke => "Mac woke",
        }
    }
}

/// Everything that arrives within `settle` of the last event, after `first`: the burst's
/// distinct reasons in arrival order.
#[must_use]
pub fn gather(first: Event, events: &Receiver<Event>, settle: Duration) -> Vec<Event> {
    coalesce(first, settle, |wait| events.recv_timeout(wait).ok())
}

/// [`gather`], where `next` waits up to the time it is given for one more event.
fn coalesce(
    first: Event,
    settle: Duration,
    mut next: impl FnMut(Duration) -> Option<Event>,
) -> Vec<Event> {
    let mut burst = vec![first];
    while let Some(event) = next(settle) {
        if !burst.contains(&event) {
            burst.push(event);
        }
    }
    burst
}

/// The cameras a burst is about: each one that appeared, and, after a wake, every camera
/// (`None`), because the Mac does not say which devices lost their settings while it slept.
#[must_use]
pub fn targets(burst: &[Event]) -> Option<Vec<Device>> {
    if burst.contains(&Event::Woke) {
        return None;
    }
    let mut devices = Vec::new();
    for event in burst {
        if let Event::Started(d) | Event::Plugged(d) = event
            && !devices.contains(d)
        {
            devices.push(*d);
        }
    }
    Some(devices)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIYO: Device = Device {
        vendor_id: 0x1532,
        product_id: 0x0E05,
    };
    const BRIO: Device = Device {
        vendor_id: 0x046D,
        product_id: 0x085E,
    };

    const SETTLE: Duration = Duration::from_millis(1500);

    /// `first` and then `later` events, each that long after the one before it: the bursts they
    /// come in, waited for in scripted time.
    fn bursts(first: Event, later: &[(Duration, Event)]) -> Vec<Vec<Event>> {
        let mut later = later.iter().copied().peekable();
        let mut bursts = vec![coalesce(first, SETTLE, |wait| {
            later.next_if(|(after, _)| *after <= wait).map(|(_, e)| e)
        })];
        while let Some((_, first)) = later.next() {
            bursts.push(coalesce(first, SETTLE, |wait| {
                later.next_if(|(after, _)| *after <= wait).map(|(_, e)| e)
            }));
        }
        bursts
    }

    #[test]
    fn a_burst_is_coalesced_into_its_distinct_reasons_in_order() {
        // The window runs from the last event, a repeat included, not from the first.
        let later = [Event::Plugged(KIYO), Event::Woke, Event::Plugged(BRIO)];
        assert_eq!(
            bursts(Event::Woke, &later.map(|event| (SETTLE, event))),
            [[Event::Woke, Event::Plugged(KIYO), Event::Plugged(BRIO)]]
        );
    }

    #[test]
    fn events_after_the_settle_window_start_the_next_burst() {
        let late = SETTLE + Duration::from_millis(1);
        assert_eq!(
            bursts(
                Event::Started(KIYO),
                &[(late, Event::Plugged(KIYO)), (late, Event::Woke)]
            ),
            [
                [Event::Started(KIYO)],
                [Event::Plugged(KIYO)],
                [Event::Woke]
            ]
        );
    }

    #[test]
    fn a_burst_is_read_from_the_agents_channel() {
        let (events, received) = std::sync::mpsc::channel();
        // The event comes while the burst is open; with its sender gone the burst ends there, not
        // after the window.
        let sender = std::thread::spawn(move || events.send(Event::Woke).unwrap());
        assert_eq!(
            gather(Event::Started(KIYO), &received, Duration::MAX),
            [Event::Started(KIYO), Event::Woke]
        );
        sender.join().unwrap();
    }

    #[test]
    fn every_event_says_why_it_fired() {
        assert_eq!(Event::Started(KIYO).reason(), "agent started");
        assert_eq!(Event::Plugged(KIYO).reason(), "camera plugged in");
        assert_eq!(Event::Woke.reason(), "Mac woke");
    }

    #[test]
    fn a_plug_in_targets_its_camera_and_a_wake_targets_all() {
        let plugged = [
            Event::Plugged(KIYO),
            Event::Started(BRIO),
            Event::Plugged(KIYO),
        ];
        assert_eq!(targets(&plugged), Some(vec![KIYO, BRIO]));
        assert_eq!(targets(&[Event::Plugged(KIYO), Event::Woke]), None);
    }
}
