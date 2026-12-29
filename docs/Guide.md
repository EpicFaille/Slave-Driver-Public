# Operating guide

[Back to the project](../README.md) · [Build and test](Development.md)

## First live run

1. Keep the EXE in a stable location. Close the demo, then run `SlaveDriver.exe` without arguments. Confirm **LIVE** at the top. Minimize to keep scanning or close to exit.
2. Paste `%USERPROFILE%\Slave Driver\Intake` into Explorer. Copy in a small, disposable sample. Leave other projects, private records and backups outside these folders.
3. Wait for **Scan complete**. Change folders with the path selector or **Up**. Toggle **Include subfolders** to change the scope. Search can match a whole group through just one row. Check the selection count before you approve.
4. Use **Needs review** for individual decisions or **Groups** to review by related names, category, folder or file type. Suggested locations are hints. You choose where to put the files yourself.

The app compares two scans. A stalled copy can look stable. Finish transfers before reviewing. The limit is 50,000 entries per scan. Read errors and the scan limit block label approvals. The footer distinguishes unreadable entries from deliberate exclusions.

In **Settings**, set the normal scan interval to 2–600 seconds (default 8) and the alert threshold to 1–500 arrivals (default 25). Imports poll every 2 seconds. Use one exact name or extension pattern per line, such as `*.png`. Links, certain sensitive names, temporary downloads and other unsupported entries can be skipped. Name checks cannot establish confidentiality. Changing settings resets the **New** filter baseline.

## Labels and local records

Only approvals marked **Use for training** contribute examples. Two distinct matching filenames must support a label. When votes disagree, the winner needs more than twice the combined opposing votes. Otherwise the classifier can ask for a decision. Matching words do not establish that a file belongs to a project.

Use **Ledger** to correct, restore or revoke a decision. A correction changes the selected record. It can also change later suggestions if you allow training. Earlier events remain in history. Reopen the app if it reports a ledger reload failure.

Live state lives in `%LOCALAPPDATA%\Slave Driver Public`. Close the dashboard and disable the scheduled check before backing it up.

| File | Data |
| --- | --- |
| `decisions.sqlite` | Relative file paths, versions, labels, training choices, review history and grouping preferences |
| `monitor.txt` | Saved scanning preferences and exclusions |
| `cleanup.sqlite` | Batch names, metadata fingerprints, timing, holds and events |

These files can contain sensitive information. Keep them out of public bug reports.

## Cleanup is a separate workflow

![Cleanup demo with one eligible batch, one waiting and one held as a possible dependency](Cleanup.png)

Only place known disposable batches in `%USERPROFILE%\Slave Driver\Cleanup`. A sample layout looks like this.

```text
Cleanup/
  2026-01-15 - Export experiment/
    Cleanup record.txt
    sample.dat
```

Use the prefix `YYYY-MM-DD - ` and a nonempty top-level `Cleanup record.txt` or `Cleanup record.md`. Record the source, purpose, size and reason for holding the batch. The app checks for a record, and you must verify what it says.

- **Timing.** Default checks run daily at 04:00 local time with a 14-day hold. Click or drag the numbers to set a 1–365 day interval, local hour and minute, and a 1–365 day hold. Use **Apply** to save or **Undo** to discard edits.
- **While closed.** The dashboard checks due work while running. To register the current schedule for the signed-in account, run `.\SlaveDriver.exe --install-cleanup` from its permanent location. Applying schedule changes in live mode also registers or updates **Slave Driver Public - Cleanup check**. It runs `--cleanup-check` and exits. It can catch up after a missed run without waking the PC. The schedule switch and intake pause are independent.
- **Eligibility.** Time starts at first successful observation. Changes to names, identities, sizes or timestamps can restart the hold. Checks include repository markers, dependency hints, shared or busy files and links. The limits are 1,000 batches and 10,000 entries per batch. A metadata fingerprint cannot prove that the contents are unchanged or unused.
- **Approval.** **Check now** runs an inspection. **Review selected** lists entire folders. Confirm only if you have verified every item, including the record. The app rechecks the selection before asking Windows to recycle it. A scheduled check alone never grants approval.
- **Recovery.** If the result is unconfirmed, inspect both the source folder and Windows Recycle Bin before retrying. Use **Restore** in the bin if available. Keep independent backups of important data.

## Stop or remove

Turn **Schedule off**, click **Apply**, and verify the task is disabled in Windows Task Scheduler. Close the app. If retiring or moving the EXE, remove only the task named **Slave Driver Public - Cleanup check** after checking its action points to your EXE. You can then remove the executable. Your intake files, cleanup batches and local databases remain separate. Keep any data you still need.
