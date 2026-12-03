use mt_engine as _;

#[test]
fn mt_engine_is_a_workspace_member() {
    assert_eq!(env!("CARGO_PKG_NAME"), "mt-engine");
}
