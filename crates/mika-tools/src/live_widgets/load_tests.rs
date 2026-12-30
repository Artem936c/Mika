use super::load::*;
use crate::observe::Proc;

fn reading(cpu: f32) -> Counters {
    Counters {
        cpu: Some(cpu),
        memory: Some(50.),
        disk: Some(34.),
        gpu: None,
    }
}
fn process(pid: u32, started: u64) -> Proc {
    Proc {
        name: "render.exe".into(),
        pid,
        started,
    }
}
#[test]
fn before_during_after_require_the_same_export_and_real_measurements() {
    let mut timeline = Timeline::default();
    timeline.watch("Render.exe").unwrap();
    for (at, cpu, tasks) in [
        (101, 10., Some(vec![])),
        (104, 20., Some(vec![])),
        (107, 70., Some(vec![process(51, 105)])),
        (110, 74., Some(vec![process(51, 105)])),
        (113, 95., None),
        (116, 19., Some(vec![])),
        (119, 17., Some(vec![])),
    ] {
        timeline.sample(at, reading(cpu), tasks.as_deref());
    }
    let view = timeline.view();
    assert_eq!(view.phase, Stage::After);
    assert_eq!(view.began, Some(107));
    assert_eq!(view.ended, Some(116));
    assert_eq!(view.before.cpu, Some(15.));
    assert_eq!(view.during.cpu, Some(72.));
    assert_eq!(view.after.cpu, Some(18.));
    assert!(view.before.gpu.is_none() && view.during.gpu.is_none() && view.after.gpu.is_none());
    timeline.sample(122, reading(93.), Some(&[process(51, 121)]));
    assert_eq!(timeline.view().after.cpu, Some(18.));
    timeline.watch("").unwrap();
    let text = serde_json::to_string(&timeline.view()).unwrap();
    assert!(!text.contains("render") && !text.contains("\"pid\""));
}
#[test]
fn no_guess_for_blanks_stale_clocks_or_ambiguous_processes() {
    let mut timeline = Timeline::default();
    for bad in [
        "..\\tool.exe",
        "-param",
        "a.exe /q",
        "*.exe",
        "../tool.exe",
        "a.bat",
        "foo\nbar.exe",
    ] {
        assert!(timeline.watch(bad).is_err());
    }
    timeline.watch("tool.exe").unwrap();
    timeline.watch("render.exe").unwrap();
    timeline.sample(
        101,
        reading(f32::NAN),
        Some(&[process(2, 9), process(3, 11)]),
    );
    assert_eq!(timeline.view().phase, Stage::Unknown);
    assert_eq!(timeline.view().history[0].data.cpu, None);
    timeline.sample(102, reading(101.), Some(&[process(2, 9)]));
    assert_eq!(timeline.view().history[1].data.cpu, None);
    timeline.sample(95, reading(15.), Some(&[]));
    assert_eq!(timeline.view().history.len(), 1);
    for n in 96..370 {
        timeline.sample(n, reading(30.), Some(&[]));
    }
    assert!(timeline.view().history.len() <= 120);
}
#[test]
fn gpu_measures_busiest_engine_instead_of_adding_all_engines() {
    let rows = [
        (
            "pid_50_luid_0x00000000_0x00000319_phys_0_eng_0_engtype_3D",
            30.,
        ),
        (
            "pid_88_luid_0x00000000_0x00000319_phys_0_eng_0_engtype_3D",
            41.,
        ),
        (
            "pid_90_luid_0x00000000_0x00000319_phys_0_eng_1_engtype_Copy",
            63.,
        ),
        (
            "pid_12_luid_0x00000000_0x00000444_phys_0_eng_0_engtype_3D",
            42.,
        ),
        ("broken", 96.),
        ("unavailable", f64::NAN),
    ];
    assert_eq!(gpu_busiest(rows), Some(71.));
    assert_eq!(gpu_busiest([]), None);
}
