# Slave Driver

**A local file review desk for Windows.** Slave Driver helps you decide what belongs together after a big import. It groups related files, suggests labels from examples you approve, and shows which copies have identical contents. Your files stay in place while you review them.

**0.3.1 · Windows x64 · Experimental prerelease**

[Download and verify the EXE](https://github.com/EpicFaille/Slave-Driver-Public/releases/tag/v0.3.1) · [Operating guide](docs/Guide.md) · [Build and architecture](docs/Development.md)

![The demo groups 85 files into nine review groups. Six Lumen assets are selected together.](docs/Preview.png)

## What problem does it solve?

Imagine unpacking a character model, its rig, animations, textures and notes. Sorting by extension would scatter them across five categories. Here, the shared name **Lumen** puts six files in one review group. You can label the whole group, leave the notes out, or correct individual choices later.

The four counters describe the selected folder and optionally its descendants. **Volume** shows capacity for the entire volume. **Storage** totals the eligible files in the current scope. **Needs review** counts files awaiting a decision. **Groups** counts the decisions you might be able to make together.

## Try it with 85 sample files

Close any running instance first. A second launch brings the existing window forward. Download the unsigned EXE from [Releases](https://github.com/EpicFaille/Slave-Driver-Public/releases/tag/v0.3.1), open PowerShell in its folder and run

```powershell
.\SlaveDriver.exe --demo
```

Check for **DEMO** in the header. This mode uses sample records in memory.

1. Open **Groups** and choose **Lumen**. Click one row, then Ctrl-click a second. Check that the header says **2 selected**.
2. Enter **Characters**, check **Use for training**, and approve those two files. See what the app suggests for the other four. You can change the suggestion or skip it.
3. Open **Ledger** to inspect or revoke a decision. Try **Storage → Compare contents** at the intake root to see a simulated match.
4. Open **Cleanup** and try **Select eligible → Review selected**. This demo uses a fixed example clock and simulated recycling. Closing the app discards your demo changes.

## What can it change?

| Action | Effect in live mode |
| --- | --- |
| Review an import | Reads names and metadata under `%USERPROFILE%\Slave Driver\Intake`. Approval saves labels locally. No automatic moves, renames or deletions. |
| Train the classifier | Uses only examples you mark for training. It compares words in filenames locally. No hosted model or account is required. |
| Compare contents | Reads same-size candidates and compares SHA-256 hashes. Identical copies may still be required by different programs. |
| Open a file | Hands it to the associated Windows application. Only open files you trust. |
| Schedule cleanup checks | Inspects a separate **Cleanup** folder. Applying a live schedule can register a Windows task. That task cannot recycle files. |
| Confirm recycling | Asks Windows to send **entire selected eligible folders**, including their records, to the Recycle Bin. Verify dependencies and backups yourself first. |

**Double-clicking the EXE starts LIVE mode.** It creates dedicated per-user folders. It does not inventory the whole computer. Use copies of disposable files for your first live trial. Local history includes filenames and labels and has no separate encryption.

Read the [operating guide](docs/Guide.md) before using real data. It covers exclusions, scheduling, recovery, limitations and removal. The [developer guide](docs/Development.md) explains how to build and test the Rust workspace.

## Current limits

Related names are clues. Two different bundles can share a shortened display name, and one explanation can represent several files. Check the selected names before approving. Large imports may make search slow. There is no automatic filing, cloud sync, document analysis or whole-drive cleanup in this build.

[0.3.1 patch notes](docs/0.3.1.md) · [Report a reproducible problem](https://github.com/EpicFaille/Slave-Driver-Public/issues). Use invented filenames and remove personal paths from screenshots and logs.
