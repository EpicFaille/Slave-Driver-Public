use super::store::Result;
use chrono::{Days, Local, TimeZone};
use windows::Win32::{
    Foundation::{VARIANT_FALSE, VARIANT_TRUE},
    System::{Com::*, TaskScheduler::*},
};
use windows_core::{BSTR, Interface, VARIANT};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub enabled: bool,
    pub interval: i64,
    pub hour: u32,
    pub minute: u32,
    pub days: i64,
}
impl Default for Plan {
    fn default() -> Self {
        Self {
            enabled: true,
            interval: 1,
            hour: 4,
            minute: 0,
            days: 14,
        }
    }
}

pub fn now() -> i64 {
    Local::now().timestamp()
}
fn local(t: i64) -> Result<chrono::DateTime<Local>> {
    Local
        .timestamp_opt(t, 0)
        .single()
        .ok_or_else(|| "Invalid timestamp".into())
}
pub fn display(t: i64) -> String {
    if t == 0 {
        return "Never".into();
    }
    local(t)
        .map(|v| v.format("%b %d, %Y  %H:%M").to_string())
        .unwrap_or_else(|_| "Unavailable".into())
}

impl Plan {
    pub fn next(self, after: i64, previous: i64) -> Result<i64> {
        if !(1..=365).contains(&self.interval)
            || !(1..=365).contains(&self.days)
            || self.hour > 23
            || self.minute > 59
        {
            return Err("Out of range schedule".into());
        }
        let today = local(after)?.date_naive();
        let mut date = today;
        if previous > 0 {
            let base = local(previous)?.date_naive();
            let elapsed = (today - base).num_days().max(0);
            date = base
                .checked_add_days(Days::new((elapsed / self.interval * self.interval) as u64))
                .ok_or("Bad date")?;
        }
        for _ in 0..2 {
            let t = date
                .and_hms_opt(self.hour, self.minute, 0)
                .ok_or("Invalid clock")?;
            for offset in 0..=180 {
                if let Some(time) = Local
                    .from_local_datetime(&(t + chrono::Duration::minutes(offset)))
                    .earliest()
                {
                    if time.timestamp() > after {
                        return Ok(time.timestamp());
                    }
                    break;
                }
            }
            date = date
                .checked_add_days(Days::new(if previous == 0 {
                    1
                } else {
                    self.interval as u64
                }))
                .ok_or("Bad date")?;
        }
        Err("Cannot schedule local time".into())
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

const TASK: &str = "Slave Driver Public - Cleanup check";
const ARG: &str = "--cleanup-check";
const DESCRIPTION: &str =
    "Slave Driver inspects held cleanup batches. No recycling runs in this task.";

pub fn register(plan: Plan, next: i64) -> Result<()> {
    let path = std::env::current_exe()?;
    let exe = path.to_str().ok_or("Invalid executable path")?;
    let start = local(next)?.format("%Y-%m-%dT%H:%M:%S").to_string();
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let empty = VARIANT::default();
        service.Connect(&empty, &empty, &empty, &empty)?;
        let folder = service.GetFolder(&BSTR::from("\\"))?;
        let task = BSTR::from(TASK);
        let mode = match folder.GetTask(&task) {
            Ok(existing) => {
                let old = existing.Definition()?;
                let mut description = BSTR::new();
                old.RegistrationInfo()?.Description(&mut description)?;
                let actions = old.Actions()?;
                let mut count = 0;
                actions.Count(&mut count)?;
                let action: IExecAction = actions.get_Item(1)?.cast()?;
                let mut target = BSTR::new();
                let mut args = BSTR::new();
                action.Path(&mut target)?;
                action.Arguments(&mut args)?;
                if description != DESCRIPTION || count != 1 || target != exe || args != ARG {
                    return Err("Task name is already in use".into());
                }
                TASK_UPDATE
            }
            Err(e) if e.code().0 as u32 == 0x80070002 => TASK_CREATE,
            Err(e) => return Err(e.into()),
        };
        let def = service.NewTask(0)?;
        def.RegistrationInfo()?
            .SetDescription(&BSTR::from(DESCRIPTION))?;
        let principal = def.Principal()?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_LUA)?;
        let settings = def.Settings()?;
        settings.SetEnabled(if plan.enabled {
            VARIANT_TRUE
        } else {
            VARIANT_FALSE
        })?;
        settings.SetStartWhenAvailable(VARIANT_TRUE)?;
        settings.SetWakeToRun(VARIANT_FALSE)?;
        settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
        settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
        settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
        settings.SetExecutionTimeLimit(&BSTR::from("PT10M"))?;
        let trigger: IDailyTrigger = def.Triggers()?.Create(TASK_TRIGGER_DAILY)?.cast()?;
        trigger.SetStartBoundary(&BSTR::from(start.as_str()))?;
        trigger.SetDaysInterval(plan.interval as i16)?;
        let action: IExecAction = def.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
        action.SetPath(&BSTR::from(exe))?;
        action.SetArguments(&BSTR::from(ARG))?;
        folder.RegisterTaskDefinition(
            &task,
            &def,
            mode.0,
            &empty,
            &empty,
            TASK_LOGON_INTERACTIVE_TOKEN,
            &empty,
        )?;
    }
    Ok(())
}
