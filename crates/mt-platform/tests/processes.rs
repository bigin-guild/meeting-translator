//! `proc_capture`'s process-tree rules on a fictional process list. The expected answers were checked once
//! against Python's `root_pid` and `running_apps` with `processes()` replaced by the same list.

use mt_platform::process::{
    MEETING_APPS, MIN_BUILD, Process, root_pid, running_apps, supported_build,
};

fn procs() -> Vec<Process> {
    [
        (4, 0, "System"),
        (100, 4, "explorer.exe"),
        (200, 100, "chrome.exe"),
        (210, 200, "chrome.exe"),
        (220, 200, "chrome.exe"),
        (150, 100, "Chrome.EXE"),
        (300, 999, "ms-teams.exe"),
        (310, 300, "ms-teams.exe"),
        (400, 100, "Zoom.exe"),
        (500, 100, "notepad.exe"),
        (600, 4, "ΣΟΦΙΑ.EXE"),
        (610, 4, "zalo.exe"),
        (620, 610, "ZALO.exe"),
        (700, 100, "a.exe"),
        (700, 100, "b.exe"),
    ]
    .into_iter()
    .map(|(pid, parent, exe)| Process {
        pid,
        parent,
        exe: exe.to_string(),
    })
    .collect()
}

#[test]
fn root_pid_matches_python() {
    let p = procs();
    let cases: [(&str, Option<u32>); 11] = [
        ("chrome.exe", Some(150)),
        ("CHROME.exe", Some(150)),
        ("ms-teams.exe", Some(300)),
        ("zoom.exe", Some(400)),
        ("notepad.exe", Some(500)),
        ("missing.exe", None),
        ("σοφια.exe", Some(600)),
        ("zalo.exe", Some(610)),
        ("a.exe", None),
        ("b.exe", Some(700)),
        ("system", Some(4)),
    ];
    for (exe, want) in cases {
        assert_eq!(root_pid(&p, exe), want, "{exe}");
    }
    assert_eq!(root_pid(&[], "chrome.exe"), None);
}

#[test]
fn running_apps_and_build_match_python() {
    assert_eq!(
        running_apps(&procs()),
        ["chrome.exe", "ms-teams.exe", "zalo.exe", "zoom.exe"]
    );
    assert!(running_apps(&[]).is_empty());

    let want = [
        ("ms-teams.exe", "Microsoft Teams"),
        ("teams.exe", "Microsoft Teams (cũ)"),
        ("zoom.exe", "Zoom"),
        ("chrome.exe", "Google Chrome (Meet…)"),
        ("msedge.exe", "Microsoft Edge (Meet…)"),
        ("firefox.exe", "Firefox"),
        ("slack.exe", "Slack"),
        ("webexmta.exe", "Webex"),
        ("ciscocollabhost.exe", "Webex"),
        ("skype.exe", "Skype"),
        ("discord.exe", "Discord"),
        ("lark.exe", "Lark"),
        ("zalo.exe", "Zalo"),
    ];
    assert_eq!(MEETING_APPS, want);

    assert_eq!(MIN_BUILD, 20348);
    assert!(!supported_build(20347));
    assert!(supported_build(20348));
    assert!(supported_build(26100));
}
