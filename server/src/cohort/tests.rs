use super::*;
use seamone_fl_contract::ModelKey;

const KEY: RoundKey = RoundKey {
    model: ModelKey {
        base: [1; 32],
        adapter_layout: [2; 32],
        adapter_version: 5,
    },
    round: 8,
};
const SIZE: NonZeroU32 = NonZeroU32::new(4).unwrap();
const THREE: NonZeroU32 = NonZeroU32::new(3).unwrap();

fn devices(count: u8) -> Vec<Device> {
    (0..count).map(|index| [index; 32]).collect()
}

fn open(count: u8, minimum: NonZeroU32) -> Result<Enrollment, Refusal> {
    Enrollment::open(KEY, SIZE, devices(count), minimum)
}

#[test]
fn a_round_continues_without_an_excluded_device_when_enough_others_join() {
    let mut enrollment = open(4, THREE).unwrap();
    for device in [3, 0, 2, 0] {
        enrollment.join([device; 32], KEY).unwrap();
    }
    let cohort = enrollment.close(100).unwrap();
    assert_eq!(cohort.members(), [[0; 32], [2; 32], [3; 32]]);
    assert_eq!(cohort.offer().participants, THREE);
    assert_eq!(cohort.offer().key, KEY);
    assert_eq!(cohort.offer().expires_at_unix_seconds, 100);
}

#[test]
fn a_round_stops_when_exclusions_leave_too_few_devices() {
    let mut enrollment = open(3, THREE).unwrap();
    for device in [0, 2, 2] {
        enrollment.join([device; 32], KEY).unwrap();
    }
    assert_eq!(
        enrollment.close(100),
        Err(Refusal::TooFew {
            joined: 2,
            minimum: THREE
        })
    );
}

#[test]
fn only_invited_devices_with_a_change_for_this_version_and_round_join() {
    let mut enrollment = open(3, THREE).unwrap();
    assert_eq!(enrollment.join([9; 32], KEY), Err(Refusal::Unknown));
    let mut other_version = KEY;
    other_version.model.adapter_version = 4;
    for other in [other_version, RoundKey { round: 7, ..KEY }] {
        assert_eq!(enrollment.join([0; 32], other), Err(Refusal::Scope));
    }
    assert!(matches!(
        enrollment.close(100),
        Err(Refusal::TooFew { joined: 0, .. })
    ));
}

#[test]
fn an_invitation_cannot_expose_a_single_device_or_count_one_twice() {
    for (invited, minimum) in [
        (devices(3), NonZeroU32::MIN),
        (devices(2), THREE),
        (devices(0), THREE),
        ([devices(2), devices(2)].concat(), THREE),
    ] {
        assert!(matches!(
            Enrollment::open(KEY, SIZE, invited, minimum),
            Err(Refusal::Invitation)
        ));
    }
}
