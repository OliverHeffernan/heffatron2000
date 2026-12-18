use chrono::NaiveDateTime;
use margin_core::config::{self, Job};
use std::fs;

fn time(text: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
}

fn jobs(init: &str) -> Result<(Vec<Job>, config::Session), String> {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("init.lua"), init).unwrap();
    config::load_session(dir.path()).map(|(config, session)| (config.jobs, session))
}

fn due(job: &Job, after: &str, until: &str) -> Option<String> {
    config::due(job, time(after), time(until)).map(|at| at.format("%a %Y-%m-%d %H:%M").to_string())
}

#[test]
fn jobs_fall_due_on_their_days_at_their_times_or_intervals() {
    let (jobs, _) = jobs(
        r#"
        local run = function() end
        heffatron.schedule.add({ name = "standup", on = "all", at = { "09:00", "17:30" }, days = "weekdays", run = run })
        heffatron.schedule.add({ name = "poll", on = "all", every = "45m", run = run })
        heffatron.schedule.add({ name = "fridays", on = "all", at = "8:05", days = { "fri", "Sunday" }, run = run })
        heffatron.schedule.add({ name = "on time", on = "all", at = "09:00", days = "weekdays", catch_up = false, run = run })
        "#,
    )
    .unwrap();
    let [standup, poll, fridays, on_time] = &jobs[..] else {
        panic!("{jobs:?}")
    };
    assert!(standup.catch_up && !on_time.catch_up);
    // Without catch_up, the check just after a run's time still runs it...
    assert_eq!(
        due(on_time, "2026-12-21 08:59", "2026-12-21 09:00").as_deref(),
        Some("Mon 2026-12-21 09:00")
    );
    assert_eq!(
        due(on_time, "2026-12-21 08:59", "2026-12-21 09:01").as_deref(),
        Some("Mon 2026-12-21 09:00")
    );
    // ...but one missed while asleep is skipped, as is one minutes late.
    assert_eq!(due(on_time, "2026-12-18 08:00", "2026-12-21 12:00"), None);
    assert_eq!(due(on_time, "2026-12-21 08:30", "2026-12-21 09:05"), None);
    assert_eq!(standup.summary, "weekdays at 09:00, 17:30");
    assert_eq!(fridays.summary, "fri, Sunday at 8:05");

    // 2026-12-18 is a Friday. A check window starts after its start and includes its end.
    assert_eq!(
        due(standup, "2026-12-18 08:59", "2026-12-18 09:00").as_deref(),
        Some("Fri 2026-12-18 09:00")
    );
    assert_eq!(due(standup, "2026-12-18 09:00", "2026-12-18 09:01"), None);
    // Nothing on the weekend: Friday 17:30 is the last before Monday.
    assert_eq!(due(standup, "2026-12-18 17:30", "2026-12-21 08:59"), None);
    // Asleep from Friday morning to Monday noon, it runs once, for the latest time.
    assert_eq!(
        due(standup, "2026-12-18 08:00", "2026-12-21 12:00").as_deref(),
        Some("Mon 2026-12-21 09:00")
    );
    // After a sleep of weeks it still runs once.
    assert_eq!(
        due(standup, "2026-01-01 00:00", "2026-12-21 12:00").as_deref(),
        Some("Mon 2026-12-21 09:00")
    );

    // Every 45 minutes from midnight: 23:15 is the day's last, then 00:00.
    assert_eq!(
        due(poll, "2026-12-18 22:31", "2026-12-18 23:59").as_deref(),
        Some("Fri 2026-12-18 23:15")
    );
    assert_eq!(
        due(poll, "2026-12-18 23:16", "2026-12-19 00:00").as_deref(),
        Some("Sat 2026-12-19 00:00")
    );
    assert_eq!(due(poll, "2026-12-19 00:46", "2026-12-19 01:29"), None);

    assert_eq!(
        due(fridays, "2026-12-19 00:00", "2026-12-20 23:00").as_deref(),
        Some("Sun 2026-12-20 08:05")
    );
    assert_eq!(due(fridays, "2026-12-21 00:00", "2026-12-24 23:00"), None);
    // A clock that went backwards finds nothing.
    assert_eq!(due(fridays, "2026-12-20 09:00", "2026-12-20 08:00"), None);
}

#[test]
fn a_job_runs_its_function_with_its_name_and_time() {
    let (_, session) = jobs(
        r#"
        heffatron.schedule.add({ name = "morning", on = "all", at = "09:00", run = function(job)
          heffatron.app.new_workspace({ folder = "/tmp", name = job.name .. " " .. job.at, focus = false })
        end })
        "#,
    )
    .unwrap();
    let run = session
        .run_job("morning", "2026-12-18 09:00", None)
        .unwrap();
    let action = serde_json::to_value(&run.actions[0]).unwrap();
    assert_eq!(action["name"], "morning 2026-12-18 09:00");
    assert!(session
        .run_job("gone", "2026-12-18 09:00", None)
        .unwrap_err()
        .contains("No job"));
}

#[test]
fn bad_jobs_are_config_errors_with_file_and_line() {
    for (spec, problem) in [
        (r#"{ name = "a", on = "all", run = f }"#, "needs at"),
        (
            r#"{ name = "a", on = "all", at = "9:00", every = "5m", run = f }"#,
            "give it one",
        ),
        (
            r#"{ name = "a", on = "all", at = "24:00", run = f }"#,
            "at must be a time",
        ),
        (
            r#"{ name = "a", on = "all", every = "0m", run = f }"#,
            "every must be",
        ),
        (
            r#"{ name = "a", on = "all", every = "5s", run = f }"#,
            "every must be",
        ),
        (
            r#"{ name = "a", on = "all", at = "9:00", days = { "funday" }, run = f }"#,
            "days must be",
        ),
        (
            r#"{ name = "a", on = "all", at = "9:00" }"#,
            "run must be a function",
        ),
        (
            r#"{ name = "a", on = "all", at = "9:00", run = f, when = 1 }"#,
            "unknown field",
        ),
        (
            r#"{ name = "a", on = "all", at = "9:00", run = f, catch_up = "no" }"#,
            "catch_up must be",
        ),
        (r#"{ name = "a", at = "9:00", run = f }"#, "needs on"),
        (
            r#"{ name = "a", on = {}, at = "9:00", run = f }"#,
            "needs on",
        ),
        (
            r#"{ name = "a", on = { "pi", 3 }, at = "9:00", run = f }"#,
            "needs on",
        ),
    ] {
        let error = jobs(&format!(
            "local f = function() end\nheffatron.schedule.add({spec})"
        ))
        .err()
        .unwrap();
        assert!(
            error.contains("init.lua:2:") && error.contains(problem),
            "{spec}: {error}"
        );
    }
    let error = jobs(
        "local f = function() end\nheffatron.schedule.add({ name = \"a\", on = \"all\", at = \"9:00\", run = f })\nheffatron.schedule.add({ name = \"a\", on = \"all\", every = \"1h\", run = f })",
    )
    .err().unwrap();
    assert!(
        error.contains("init.lua:3:") && error.contains("already scheduled"),
        "{error}"
    );
}

#[test]
fn a_reload_never_runs_a_new_or_changed_job_for_a_time_already_past() {
    let first = jobs(
        r#"
        heffatron.schedule.add({ name = "same", on = "all", at = "09:00", run = function() end })
        heffatron.schedule.add({ name = "moved", on = "all", at = "10:00", run = function() end })
        "#,
    )
    .unwrap()
    .0;
    let started = time("2026-12-18 08:00");
    let before = config::reschedule(&[], &first, started);
    // At 09:00:20 the config is saved: "moved" now says 09:00, and "added" is new.
    let second = jobs(
        r#"
        heffatron.schedule.add({ name = "same", on = "all", at = "09:00", run = function() end })
        heffatron.schedule.add({ name = "moved", on = "all", at = "09:00", run = function() end })
        heffatron.schedule.add({ name = "added", on = "all", at = "09:00", run = function() end })
        "#,
    )
    .unwrap()
    .0;
    let reload = NaiveDateTime::parse_from_str("2026-12-18 09:00:20", "%Y-%m-%d %H:%M:%S").unwrap();
    let after = config::reschedule(&before, &second, reload);
    // The scheduler's last check was just before 09:00; this one runs at 09:00:30.
    let last = NaiveDateTime::parse_from_str("2026-12-18 08:59:59", "%Y-%m-%d %H:%M:%S").unwrap();
    let check = NaiveDateTime::parse_from_str("2026-12-18 09:00:30", "%Y-%m-%d %H:%M:%S").unwrap();
    let ran: Vec<&str> = after
        .iter()
        .filter(|(job, since)| config::due(job, last.max(*since), check).is_some())
        .map(|(job, _)| job.name.as_str())
        .collect();
    // The unchanged job still runs once for 09:00; the moved and added ones wait for tomorrow.
    assert_eq!(ran, ["same"]);
    assert_eq!(after[0].1, started);
    assert_eq!(after[1].1, reload);
}

#[test]
fn each_job_names_its_devices_and_device_files_run_only_there() {
    let dir = tempfile::tempdir().unwrap();
    let host = config::host();
    let here = host.device.name.clone();
    fs::create_dir(dir.path().join("devices")).unwrap();
    fs::write(
        dir.path().join("init.lua"),
        r#"
        local f = function() end
        heffatron.schedule.add({ name = "everywhere", on = "all", at = "09:00", run = f })
        heffatron.schedule.add({ name = "pi only", on = "pi", at = "09:00", run = f })
        heffatron.schedule.add({ name = "two", on = { "pi", "laptop" }, at = "09:00", run = f })
        heffatron.sidebar = "left"
        "#,
    )
    .unwrap();
    // A file for another device never runs; this device's does, then local.lua.
    fs::write(
        dir.path().join("devices/pi.lua"),
        "heffatron.font_scale = 2",
    )
    .unwrap();
    fs::write(
        dir.path().join(format!("devices/{here}.lua")),
        r#"heffatron.sidebar = "right"
        heffatron.schedule.add({ name = "mine", on = heffatron.device.name, at = "10:00", run = function() end })"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("local.lua"),
        r#"assert(heffatron.device.role == "daemon" and heffatron.device.capabilities.terminals)
        assert(not heffatron.device.capabilities.browser)
        heffatron.font_scale = 1.3"#,
    )
    .unwrap();
    let config = config::load(dir.path()).unwrap();
    assert_eq!(config.sidebar, "right");
    assert_eq!(config.font_scale, 1.3);
    let runs_here: Vec<&str> = config
        .jobs
        .iter()
        .filter(|job| job.runs_on(&here))
        .map(|job| job.name.as_str())
        .collect();
    assert_eq!(runs_here, ["everywhere", "mine"]);
    let pi: Vec<&str> = config
        .jobs
        .iter()
        .filter(|job| job.runs_on("PI"))
        .map(|job| job.name.as_str())
        .collect();
    assert_eq!(pi, ["everywhere", "pi only", "two"]);
    assert_eq!(config.jobs[2].on, ["pi", "laptop"]);
}
