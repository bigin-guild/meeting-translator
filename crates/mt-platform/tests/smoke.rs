use mt_platform as _;

#[test]
fn mt_platform_is_a_workspace_member() {
    assert_eq!(env!("CARGO_PKG_NAME"), "mt-platform");
}
