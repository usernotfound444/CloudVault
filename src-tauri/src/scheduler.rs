use anyhow::{bail, ensure, Context, Result};
use std::{fs, process::Command};

fn command() -> Command {
    let mut c = Command::new("schtasks.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
pub fn validate(interval: Option<&str>) -> Result<()> {
    match interval.unwrap_or("manual") {
        "manual" | "hourly" | "daily" | "weekly" | "monthly" => Ok(()),
        s if s.starts_with("minutes:") => {
            let n: u32 = s[8..].parse().context("Invalid interval")?;
            ensure!(
                (15..=10080).contains(&n),
                "Custom interval must be between 15 and 10080 minutes"
            );
            Ok(())
        }
        _ => bail!("Invalid schedule"),
    }
}
pub fn remove(id: &str) -> Result<()> {
    ensure!(uuid::Uuid::parse_str(id).is_ok(), "Invalid job ID");
    let out = command()
        .args(["/Query", "/TN", &format!("CloudVault-{id}")])
        .output()?;
    if !out.status.success() {
        return Ok(());
    }
    let out = command()
        .args(["/Delete", "/TN", &format!("CloudVault-{id}"), "/F"])
        .output()?;
    ensure!(
        out.status.success(),
        "Windows Task Scheduler could not remove the task"
    );
    Ok(())
}
pub fn configure(job: &crate::model::Job, root: &std::path::Path) -> Result<()> {
    ensure!(uuid::Uuid::parse_str(&job.id).is_ok(), "Invalid job ID");
    let interval = job.interval.as_deref().unwrap_or("manual");
    validate(Some(interval))?;
    if interval == "manual" {
        return remove(&job.id);
    }
    let executable = std::env::current_exe()?;
    let who = Command::new("whoami.exe")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()?;
    let text = String::from_utf8_lossy(&who.stdout);
    let sid = text
        .split('"')
        .find(|p| p.starts_with("S-1-"))
        .context("Could not identify the Windows user")?;
    let start = (chrono::Local::now() + chrono::Duration::minutes(1))
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string();
    let trigger=match interval {
        "hourly"=>format!("<TimeTrigger><Repetition><Interval>PT1H</Interval><Duration>P3650D</Duration><StopAtDurationEnd>false</StopAtDurationEnd></Repetition><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled></TimeTrigger>"),
        s if s.starts_with("minutes:")=>format!("<TimeTrigger><Repetition><Interval>PT{}M</Interval><Duration>P3650D</Duration><StopAtDurationEnd>false</StopAtDurationEnd></Repetition><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled></TimeTrigger>",&s[8..]),
        "daily"=>format!("<CalendarTrigger><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger>"),
        "weekly"=>format!("<CalendarTrigger><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled><ScheduleByWeek><WeeksInterval>1</WeeksInterval><DaysOfWeek><Monday/></DaysOfWeek></ScheduleByWeek></CalendarTrigger>"),
        "monthly"=>format!("<CalendarTrigger><StartBoundary>{start}</StartBoundary><Enabled>true</Enabled><ScheduleByMonth><DaysOfMonth><Day>1</Day></DaysOfMonth><Months><January/><February/><March/><April/><May/><June/><July/><August/><September/><October/><November/><December/></Months></ScheduleByMonth></CalendarTrigger>"),
        _=>bail!("Invalid schedule"),
    };
    let ac = if job.ac_only { "true" } else { "false" };
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>CloudVault backup</Description></RegistrationInfo>
<Triggers>{trigger}</Triggers>
<Principals><Principal id="Author"><UserId>{sid}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>{ac}</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>{ac}</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Enabled>true</Enabled></Settings>
<Actions Context="Author"><Exec><Command>{}</Command><Arguments>--run-job {}</Arguments></Exec></Actions></Task>"#,
        escape(&executable.to_string_lossy()),
        job.id
    );
    let path = root.join("work").join(format!("schedule-{}.xml", job.id));
    let mut bytes = vec![0xff, 0xfe];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(&path, bytes)?;
    let out = command()
        .args(["/Create", "/TN", &format!("CloudVault-{}", job.id), "/XML"])
        .arg(&path)
        .arg("/F")
        .output()?;
    let _ = fs::remove_file(&path);
    ensure!(
        out.status.success(),
        "Windows Task Scheduler rejected the schedule: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_intervals() {
        assert!(validate(Some("minutes:15")).is_ok());
        assert!(validate(Some("minutes:2")).is_err());
        assert!(validate(Some("bogus")).is_err());
    }
}
