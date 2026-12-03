use mt_core as _;

#[test]
fn mt_core_is_a_workspace_member() {
    assert_eq!(env!("CARGO_PKG_NAME"), "mt-core");
}
