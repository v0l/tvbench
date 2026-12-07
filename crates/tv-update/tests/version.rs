use tv_update::version::{Version, is_newer};

#[test]
fn newer_patch_minor_and_major_are_offered() {
    assert!(is_newer("0.1.0", "0.1.1"));
    assert!(is_newer("0.1.9", "0.2.0"));
    assert!(is_newer("0.9.9", "1.0.0"));
}

#[test]
fn numbers_compare_as_numbers_not_text() {
    assert!(is_newer("0.9.0", "0.10.0"));
    assert!(!is_newer("0.10.0", "0.9.0"));
}

#[test]
fn the_same_or_an_older_version_is_not_offered() {
    assert!(!is_newer("1.2.3", "1.2.3"));
    assert!(!is_newer("1.2.3", "1.2.2"));
    assert!(!is_newer("2.0.0", "1.9.9"));
}

#[test]
fn a_leading_v_and_a_missing_patch_are_accepted() {
    assert!(is_newer("v1.2", "v1.2.1"));
    assert!(!is_newer("1.2.0", "1.2"));
    assert_eq!(Version::parse("v1.2"), Version::parse("1.2.0"));
}

#[test]
fn a_release_is_newer_than_its_prerelease() {
    assert!(is_newer("1.0.0-rc1", "1.0.0"));
    assert!(!is_newer("1.0.0", "1.0.0-rc1"));
    assert!(is_newer("1.0.0-rc1", "1.0.0-rc2"));
}

#[test]
fn text_that_is_not_a_version_is_never_newer() {
    assert!(!is_newer("1.0.0", "latest"));
    assert!(!is_newer("1.0.0", ""));
    assert!(!is_newer("junk", "1.0.0"));
    assert!(!is_newer("1.0.0", "1.x.0"));
    assert!(Version::parse("1..0").is_none());
}
