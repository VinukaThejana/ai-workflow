use aiwf::doctor::telemetry_enabled;

#[test]
fn reads_codegraph_telemetry_status() {
    let on = "\nTelemetry: enabled (your saved choice)\nMachine ID: x\n";
    let off = "Telemetry: disabled (your saved choice)\n";
    assert_eq!(telemetry_enabled(on), Some(true));
    assert_eq!(telemetry_enabled(off), Some(false));
    assert_eq!(telemetry_enabled("something else entirely"), None);
}
