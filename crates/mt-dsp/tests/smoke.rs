use mt_dsp as _;

#[test]
fn mt_dsp_is_a_workspace_member() {
    assert_eq!(env!("CARGO_PKG_NAME"), "mt-dsp");
}
