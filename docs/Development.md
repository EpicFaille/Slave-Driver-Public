# Build and architecture

[Project overview](../README.md) · [Operating guide](Guide.md)

## Windows x64 build

The release used Rust 1.100.1 with the `x86_64-pc-windows-gnu` toolchain. Use that Windows GNU toolchain, a compatible linker, Cargo, rustfmt, Clippy and LLVM's `llvm-dlltool` on PATH. The build script generates an import library for the installed Windows `System32\winsqlite3.dll`. The app uses that system runtime. Cargo needs access to dependencies on the first build.

From the repository root with the GNU toolchain active, run

```powershell
cargo fmt --all --check
cargo clippy --release --workspace --all-targets --locked -- -D warnings
cargo test --workspace --release --locked
cargo test --release --no-default-features --locked
cargo build --release --locked
.\target\release\SlaveDriver.exe --demo
```

The release environment used Rust's bundled linker with `-C dlltool=llvm-dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld -C link-self-contained=yes` and remapped local build paths. Different toolchains and Windows build timestamps can change the binary digest.

The automated tests include synthetic UI interactions, in-memory databases and temporary file fixtures. The cleanup fixture needs a writable ordinary user profile outside a repository. The ignored Windows integration test can send a real disposable fixture to the Recycle Bin. Leave it disabled for routine checks.

## How a file becomes a suggestion

| Stage | Implementation | Responsibility |
| --- | --- | --- |
| Startup | [main.rs](../src/main.rs), [tray.rs](../src/tray.rs) | Validate launch modes, prepare per-user folders and coordinate the desktop instance. |
| Inventory | [intake.rs](../src/intake.rs), [scope.rs](../src/scope.rs) | Filter entries, record file versions and scope the displayed inventory. |
| Review | [association.rs](../src/association.rs), [review.rs](../src/review.rs) | Find shared filename prefixes in a folder, combine evidence and build review groups. |
| Classification | [engine](../engine/src/lib.rs) | Vote using distinct approved examples with matching name tokens. The desktop passes filenames and examples. It supplies no owner, rule or directory override. |
| Decisions | [ledger.rs](../src/ledger.rs), [decisions.rs](../src/decisions.rs) | Record decisions, changes and training permission in SQLite. |
| Comparison | [duplicates.rs](../src/duplicates.rs), [identity.rs](../src/identity.rs) | Hash candidates on request and flag possible dependencies. |
| Cleanup | [cleanup.rs](../src/cleanup.rs), [cleanup modules](../src/cleanup) | Separate inventory, schedule, event database, confirmation and Windows Shell recycling. |
| Interface | [dashboard.rs](../src/dashboard.rs), [dashboard views](../src/dashboard), [demo.rs](../src/demo.rs) | Present the live inventory or an 85-file in-memory example using egui. |

The default `classifier` feature enables the local voting engine. Building without default features keeps manual labels and file-type review. There is no background model server.

For changes to review logic, add examples for ambiguous names and missing evidence. For cleanup changes, test that questionable batches stay held. Use synthetic data in examples, tests and screenshots.
