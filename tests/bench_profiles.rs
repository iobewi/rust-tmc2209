// Compile the actual inhibited bench profiles on the host as well.
#[path = "../examples/esp32-s3/src/configuration_profiles.rs"]
mod configuration_profiles;

#[test]
fn profiles_have_distinct_expected_register_words() {
    let [a, b] = configuration_profiles::prepare().unwrap();
    // Independent literal encodings for the two fixed test vectors.
    for (profile, expected) in [
        (a, [0x1c0, 0x14010053, 0xc10d0024, 0x20f07, 3]),
        (b, [0xc0, 0x13010053, 0xc10d0020, 0x30c05, 4]),
    ] {
        assert_eq!(
            [
                profile.gconf().raw(),
                profile.chopconf().raw(),
                profile.pwmconf().raw(),
                profile.current().raw(),
                profile.powerdown().raw(),
            ],
            expected
        );
        assert_eq!(profile.tpwmthrs().raw(), 0);
        assert_eq!(profile.tcoolthrs().raw(), 0);
        assert_eq!(profile.sgthrs().raw(), 0);
        assert_eq!(profile.coolconf().raw(), 0);
    }
}
