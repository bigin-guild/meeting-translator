# C28 · Windows: moving other apps' speaker and mic to the cable (`AppRouter`) in `mt-platform`

> **Status: plan approved by the product lead (D5, 2026-12-06, through the approval hook).** Sensitive area: an
> undocumented Windows API that changes other programs' audio devices.

## Why

**Request (verbatim):** Cài đặt `AppRouter` cho Windows trong crates/mt-platform: chuyển loa và mic của app họp sang cáp ảo và trả lại, có file khôi phục. Vùng nhạy cảm (API không công khai, đổi thiết lập của app khác): plan cần product lead duyệt. Track đề xuất: M.
Spec: meeting-translator-spec handoff/loi-rust.md, change C28 và mục "Quy tắc chung"; constitution mục IV; research/hien-trang-repo-python.md mục "Phần khó"; mã F-06, F-12.
Phạm vi: mt/approute.py: `supported`, `endpoints`, `default_device`, `endpoint_id`, `cable_mic`, `get_output`, `set_output`, `AppRouter` (route, restore, recover, pending; ghi backup trước mỗi lần đổi; khóa theo tên exe).
Bằng chứng: `test_app_router`, `test_mic_router`, `test_mic_routing_kept_while_paused` chuyển thành test Rust trên bản giả; kiểm tay có ghi lại với một app họp: chuyển, trả lại khi dừng, khôi phục sau khi tắt tiến trình giữa chừng; trên bản Windows không có API thì `supported` trả về sai và không có gì bị đổi.
File backup: theo Quyết định trước Q6.
Dừng và hỏi: mọi khác biệt về GUID hay chữ ký interface so với bản Python.
Ngoài phạm vi: khi nào chuyển (phiên, C35 và C36).

F-06 ("Qua cáp ảo": the meeting apps' sound into the cable while translating, back on stop or after a crash) and
F-12 (Nói: the meeting apps' mic onto the cable's recording end, back the same way) are `mt/approute.py` at tag
`python-baseline-2026-12-03` (the file differs from the tag only by one unused variable removed in `endpoints`). The
session side, *when* to route, is already ported against the `AppRouter` trait (`mt-engine` `session/routing.rs`,
`session/mic.rs`, C35/C36) and runs only on `FakeRouter`; nothing on Windows answers the trait yet. This change makes
the real router: Windows' per-app "App volume and device preferences" set through
`Windows.Media.Internal.AudioPolicyConfig` (the API Settings and EarTrumpet use; not public), with every change written
to a restore file first so a crash never leaves Teams or Chrome playing into a cable nobody hears (constitution IV).

Sources: `meeting-translator-spec@5e57783:handoff/loi-rust.md` (C28, "Quy tắc chung", Q5, Q6, Q8),
`meeting-translator-spec@5e57783:research/hien-trang-repo-python.md` ("Phần khó khi chuyển nền tảng"),
`meeting-translator-spec@5e57783:handoff/dot-a2.md` (D5, D7), `knowledge/decisions/2026-12-audio-capture-per-process.md`
(crash-safe routing), `.claude/rules/audio.md`.

**Dependency on other changes.** The plan is written on C23's trait (`crates/mt-platform/src/route.rs`, merged) and
can be approved now. The **build needs C27 merged first**: Python's `AppRouter._playing` asks `volume.sessions()` /
`volume.capture_sessions()` (the pids with an audio session on any active output / input device), which C27 ports to
Windows. If C27 lands without a function the Windows side can call for "pids with a session, per flow", the builder
adds the smallest one next to C27's and records a deviation. `endpoints` / `endpoint_id` are also read by C27's
`app_levels` (`volume._sessions(..., device=<endpoint id>)`): whichever of C27 and C28 merges first owns them, the other
reuses them (Handoff).

## Decisions

| Decision | Ruled out | Why |
|---|---|---|
| The bookkeeping of `approute.AppRouter` (route, restore, recover, pending, backup, the exe key, `only`, own exe and own pid) is a platform-neutral `Router<O: RouteOs>` in a public module `mt_platform::router`; `RouteOs` is the seam of exactly the calls Python's tests replace: `endpoint_id`, `get_output`, `set_output`, the playing pids (`_playing`), the pids of an exe (`_pids`), and `supported`. Windows answers it with `WinRouteOs`; `WinRouter = Router<WinRouteOs>` implements `AppRouter` | Porting the logic inside the Windows module and testing only on hardware; testing it only through `FakeRouter` | The three Python tests replace exactly these functions (`approute.get_output = …`, `r._playing = …`, `r._pids = …`); the automated tests must never change a real route (rule 15). Constitution V: a trait with one real implementation needs a written reason: the test double here, and macOS in phase 3. `FakeRouter` (C23) stays the session's fake; it does not test this logic |
| `Flow { Render, Capture }` in `router` (Python's `E_RENDER = 0`, `E_CAPTURE = 1`) | Reusing `DeviceKind` | `DeviceKind` has a third value (`Loopback`) the API has no meaning for |
| Backup files (**Q6**): same names, same place, same JSON as Python. Names are constants `ROUTE_BACKUP = "route_restore.json"` (Listen) and `MIC_ROUTE_BACKUP = "mic_route_restore.json"` (Nói), in the folder of `settings.json` (`%APPDATA%\MeetingTranslator`, `app.py:597-600`); the caller passes the folder. Content is what `json.dumps({"target": t, "saved": saved})` writes: keys `target` then `saved`, separators `", "` and `": "`, non-ASCII as `\uXXXX` (`ensure_ascii`), `saved` in insertion order; deleted when nothing is pending; written before every change. Reading accepts any valid JSON object as Python's `json.loads` does, lowercases the exe keys | `serde_json`'s compact output; a new format or location | Q6: while both versions exist, whichever crashed, the other restores. Byte-identical output is checked against literal strings Python wrote (tests), so a Rust-written file is exactly what Python would have written |
| **Proposal P1, needs Danh: write the backup through a temporary file and a rename** (same bytes, same path), instead of Python's plain `write_text` | Python's in-place write (port as is, Q8) | A kill in the middle of Python's write leaves a truncated file; `recover()` then treats it as unreadable and restores nothing (T-1): exactly the "crash leaves the user without sound" constitution IV forbids. The rename is invisible to the Python reader (same name, same content), so Q6 still holds. Q8 says "port as is" for behaviour that looks wrong; this is not a behaviour another reader can see, so it is asked, not assumed. Recommended: **yes** |
| Malformed backup, port as is (**Q8**): invalid JSON, or `saved` not a mapping → nothing pending, nothing restored, and the file is left in place (Python returns before `_write`). Non-string values follow Python's `str()` for strings, integers, `true`/`false`/`null` (`"True"`, `"None"`, …); any other value type counts as malformed | Deleting or repairing the file | Q8; ticket T-1 for the product lead |
| Order (rule 7): `route`'s result lists the playing apps first, ordered by their smallest pid ascending, then the `also` apps in the order given. Python builds `_playing` from a `set` of pids, whose order is CPython's hash order (ascending for small ints, not guaranteed). After `recover`, `saved` is in sorted key order, not the file's: `serde_json` without `preserve_order` (which would need `indexmap`, outside Q5) gives sorted keys | `indexmap` (D7: outside Q5, would stop the change) | The session shows the sent names in that order (`routing.rs`); sorted pids is the closest fixed order to CPython's. Key order after a recovery only affects the next rewrite of the same file |
| The undocumented API exactly as Python calls it: class `Windows.Media.Internal.AudioPolicyConfig` through `RoGetActivationFactory`; factory IID `2a59116d-6c4f-45e0-a74f-707e3fef9258` below build 21390, `ab3d4648-e242-459f-b02f-541c70306324` from 21390; `SetPersistedDefaultAudioEndpoint` at vtable slot 25 `(UINT pid, int flow, int role, HSTRING id)` called for role eMultimedia (1) then eConsole (0); `GetPersistedDefaultAudioEndpoint` at slot 26 `(UINT pid, int flow, int role, HSTRING* id)` for eMultimedia; the id passed as `\\?\SWD#MMDEVAPI#{id}#{e6327cad-dcec-4949-ae8a-991e976a79d2}` (render) / `#{2eef81be-33fa-4800-9670-1cd474972c3f}` (capture), the null HSTRING for "the default device"; the answer cut back to `{id}`. Called through the raw vtable (the factory as a bare `IUnknown` with its IID, slots read from the vtable), as Python's `_vcall` does | An `#[interface]` declaration with placeholder methods; any other IID, slot or parameter order | The prompt's stop: **any difference in GUID or interface signature from Python stops the build and is asked**. The raw slot call keeps the Rust code the same shape as the Python one, so a reviewer can compare them line by line; the constants are public and pinned by a test against Python's literals (AC-010) |
| `windows` 0.62.2 (already a dependency, Q5) gains the feature `Win32_System_WinRT` (`RoGetActivationFactory`; `HSTRING` comes from `windows::core`). `serde_json` (Q5, already in `Cargo.lock` as a dev-dependency) becomes a normal dependency of `mt-platform` to read the backup. No new crate | `keyring`-style wrappers or any crate outside Q5 | D7 / Q5 |
| `supported` = Windows build ≥ 17134 (1803, per-app devices), Python's rule, through C25's real-build reader (`RtlGetVersion`). When it is false, `route`, `restore` and `recover` return `Unsupported("AppRouter")` before any call, `pending` is false, and no file is read, written or deleted | Python's behaviour of failing inside the first COM call | The request: "trên bản Windows không có API thì `supported` trả về sai và không có gì bị đổi". Python's callers check `supported()` first (`app.py:1736`, `2192`, `2203`; the Rust session does too, `routing.rs` `wanted`), so for them this is the same; it also makes `recover` on such a build a no-op that leaves the file for a later Windows. A build ≥ 17134 where the factory is missing (a Windows update removed it) fails in `get_output` with the HRESULT text and changes nothing (AC-004) |
| Messages kept word for word (rule 5): `không thấy thiết bị phát “<name>”` / `không thấy thiết bị thu “<name>”` (`endpoint_id`), `<what> failed: HRESULT 0x%08X` (`_check`, with `RoGetActivationFactory`, `GetPersistedDefaultAudioEndpoint`, `SetPersistedDefaultAudioEndpoint`, `WindowsCreateString`) as `PlatformError::Failed` | | The session shows them inside its own note (`routing.rs`, `mic.rs`) |
| `cable_mic` and `default_device` are already ported: `device::cable_mic` + `Wasapi::cable_mic` (C24, `VirtualMic`) and `Wasapi::default_output` (C24, "as approute.default_device"). `default_device(E_CAPTURE)` has no caller at the tag (`audio.py:473` is its only caller, render) and is not added | A second copy in the router | Constitution V; the request lists them because they live in `approute.py` |
| Own process: the exe is `std::env::current_exe()`'s file name, lowercased (Python: `os.path.basename(sys.executable)`); our own pid (`std::process::id()`) is never moved even under another name | | `_allowed` and `_pids` / `_playing` in Python |
| **Proposal P2, needs Danh: a manual driver** `crates/mt-platform/examples/route_manual.rs`, run only by hand: `cargo run -p mt-platform --example route_manual -- show | route <device> [--mic] | restore [--mic] | recover [--mic]`, using the real backup folder. Built (not run) by `cargo test`, linted by clippy | No driver (the manual check then waits for the Tauri app or a later `mt-cli` change); an `#[ignore]` test that routes | The manual checks below need something that calls the real router; nothing does yet (`mt-cli` has no routing, Python's `main.py` neither). An example is never run by `cargo test`; an ignored test would run under `cargo test -- --ignored`, which must never move real devices. Recommended: **yes** |

**Approval (Danh, 2026-12-06, `Approve plan`).** Danh approved the plan as written, which accepts its proposals:
`Router<O: RouteOs>` as the seam; Q6 file names `route_restore.json` / `mic_route_restore.json`; **P1 yes** (the backup
written to a temporary file and renamed over the old one); `supported` by build 17134; AC-010 pinning the IIDs and slots
25/26; **P2 yes** (the example `route_manual`, only for the manual check, never run by an agent or a test).

**Adjusted at build start, after C27 merged** (each also a line in the state file's `## Deviations`):

| Decision | Ruled out | Why |
|---|---|---|
| The backup is read and written with `mt_core::pyjson` (Python's `json.loads`, key order kept), as C27's restore file is; `ensure_ascii` is applied on top of its compact writer. `serde_json` stays a dev-dependency | Making `serde_json` a dependency | C27 merged with `pyjson` for the same job; one JSON reader for both restore files, no new dependency. `pyjson` keeps the file's key order, so after `recover` `saved` is in the file's order (Python's), not sorted |
| `RoGetActivationFactory` declared through `windows::core::link!` with the IID as a parameter, as the `windows` crate itself declares it; no new `windows` feature | The `Win32_System_WinRT` feature | The crate's wrapper takes the IID from a type, and the IID here depends on the build; the raw declaration takes it as Python passes it. Smaller than adding a feature |
| `RouteOs` gives the machine's facts (processes, the pids with an audio session per flow, the endpoints by name, get/set output, own pid, supported); `Router` derives `_playing`, `_pids` and `endpoint_id` from them | A seam replacing `_playing`, `_pids` and `endpoint_id` whole | More of Python's logic runs under the tests (who counts as playing, our own pid, name lookup), and the Windows side stays a thin layer of OS calls |
| A backup that cannot be written before a change: that app is not changed (and counts as the route's error) | Python's `_write` swallowing the error and changing the device anyway | Constitution IV: a change with no record could not be put back after a crash. Invisible when the write works; the other writes (after a restore, the target) still ignore failures as Python does |
| `Router::new` takes the backup file's path (`Option<PathBuf>`), as C27's `OriginalVolume::new` does; `ROUTE_BACKUP` / `MIC_ROUTE_BACKUP` name it in the settings folder | Passing the folder | Same shape as C27; Python's `AppRouter(backup=…)` takes the path too |

## Acceptance criteria

All automated tests run on `Router` with a recording fake `RouteOs` in a temp folder, except AC-010 (pure constants) and
AC-011 (read-only on real Windows). None of them changes a real device, volume or route, or touches the real files in
`%APPDATA%\MeetingTranslator`.

- **AC-001** (`test_app_router`, part 1) `route(cable, also)` sends every app playing now and every running app of `also` that is not yet sent (an `also` app not running is skipped), returns the exes sent this time, and at every `set_output` the backup already holds what that app had before; a second `route` to the same cable sends nothing and makes no `set_output`.
- **AC-002** (`test_app_router`, part 2) After a crash, a new router over the same backup file puts each app back on the device it had (the default device `""` or its own choice), removes the file, and is not `pending`.
- **AC-003** (`test_app_router`, part 3) `restore` puts back the sent apps that run now; one not running stays pending (and in the backup) and is put back by the first `restore` after it runs again.
- **AC-004** (`test_app_router`, part 4) An app Windows refuses (`get_output` fails, e.g. not playing yet) is skipped without error while the others are sent, and start, stop, start gives the same result; when not one playing app can be sent, `route` fails with Python's text (`GetPersistedDefaultAudioEndpoint failed: HRESULT 0x80070057`), nothing is pending and no backup is left. An app whose every `set_output` fails is taken out of the backup again.
- **AC-005** (`test_mic_router`) With `Flow::Capture` and `only` = the meeting apps, every OS call uses the capture flow; only the allowed apps move (our own exe and a recorder keep the real mic); routing to another cable moves the apps already sent and keeps what they had before; `recover` after a crash gives each its own mic back and removes the file.
- **AC-006** (`test_mic_routing_kept_while_paused`, router side) A `route` repeated every poll to the same cable while the session is paused keeps every sent app on the cable: no `set_output`, no restore, `pending` stays true. (The session side, `crates/mt-engine/tests/session_mic.rs` › `mic_routing_kept_while_paused`, is already ported and must keep passing.)
- **AC-007** (Q6) The backup is written exactly as Python's `json.dumps` writes it (literal strings Python produced: the default device `""`, a device id, a non-ASCII exe name, insertion order), under `route_restore.json` / `mic_route_restore.json`; a file Python wrote is read and restored by the Rust router, exe keys lowercased.
- **AC-008** (Q8) A malformed backup (not JSON, `saved` not a mapping, a value that is a list) restores nothing, does not panic, and the file is left in place; `str()`-like values (`null`, `true`, a number) are read as Python's `str()` reads them.
- **AC-009** `supported_build` is false below 17134 and true from it; a router whose OS is unsupported says `supported() == false`, returns `Unsupported("AppRouter")` from `route`, `restore` and `recover`, makes no OS call, and leaves the backup folder untouched.
- **AC-010** The API's constants equal Python's literals: class name, both factory IIDs and the build (21390) that picks them, slots 25 and 26, the role order (eMultimedia, eConsole), both interface suffixes of the full id; `full_id` / `short_id` convert as Python (`""` stays `""`, the `\\?\SWD#MMDEVAPI#` prefix and the `#{…}` suffix cut off).
- **AC-011** On Windows (skip without an output device): `endpoints(Render)` and `endpoints(Capture)` give the same names as C24's device list, each with an id; `endpoint_id` finds a device by its exact name and by a part of it ignoring case, and an unknown name fails with `không thấy thiết bị phát “…”` / `thu`; `get_output` of our own process answers a short id, `""`, or a `Failed` with an HRESULT. No `set_output` is called.
- **AC-012** (manual) With a meeting app in a call, using the driver (P2): Listen route to `CABLE Input` and back; Nói mic route to `CABLE Output` and back; each checked in Windows Settings › App volume and device preferences; the process killed (`taskkill /F`) while routed, then `recover` restores both; the Rust router recovers a backup the Python app left, and the Python app recovers one the Rust router left (Q6). Screenshots of each step.

## Acceptance tests

| AC | Test | Run |
|---|---|---|
| AC-001 | crates/mt-platform/tests/router.rs › routes_playing_and_running_apps_with_backup_first | `cargo test -p mt-platform --test router routes_playing_and_running_apps_with_backup_first` |
| AC-002 | crates/mt-platform/tests/router.rs › recover_after_crash_puts_each_back | `cargo test -p mt-platform --test router recover_after_crash_puts_each_back` |
| AC-003 | crates/mt-platform/tests/router.rs › app_not_running_is_restored_when_it_runs | `cargo test -p mt-platform --test router app_not_running_is_restored_when_it_runs` |
| AC-004 | crates/mt-platform/tests/router.rs › refused_apps_are_skipped_and_total_refusal_fails | `cargo test -p mt-platform --test router refused_apps_are_skipped_and_total_refusal_fails` |
| AC-005 | crates/mt-platform/tests/router.rs › mic_router_moves_only_meeting_apps | `cargo test -p mt-platform --test router mic_router_moves_only_meeting_apps` |
| AC-006 | crates/mt-platform/tests/router.rs › repeated_route_while_paused_keeps_apps_sent | `cargo test -p mt-platform --test router repeated_route_while_paused_keeps_apps_sent` |
| AC-007 | crates/mt-platform/tests/router.rs › backup_bytes_and_python_file_match | `cargo test -p mt-platform --test router backup_bytes_and_python_file_match` |
| AC-008 | crates/mt-platform/tests/router.rs › malformed_backup_restores_nothing | `cargo test -p mt-platform --test router malformed_backup_restores_nothing` |
| AC-009 | crates/mt-platform/tests/router.rs › unsupported_build_changes_nothing | `cargo test -p mt-platform --test router unsupported_build_changes_nothing` |
| AC-010 | crates/mt-platform/tests/router.rs › api_constants_match_python | `cargo test -p mt-platform --test router api_constants_match_python` |
| AC-011 | crates/mt-platform/tests/router_windows.rs › endpoints_and_ids_read_only | `cargo test -p mt-platform --test router_windows endpoints_and_ids_read_only` |
| AC-012 | manual | Needs a meeting app in a call, VB-Cable, a person and the Python app; changes real per-app devices, so never automated (rule 15). Danh runs it in đợt B; until then recorded "chưa làm" |

### AC-012 manual script (for Danh, đợt B)

1. Close the Python app. Note Teams' speaker and mic in Windows Settings › System › Sound › Volume mixer (screenshot).
2. Start a test call in Teams. `route_manual route "CABLE Input"` → Teams' output shows CABLE Input; `%APPDATA%\MeetingTranslator\route_restore.json` exists and holds Teams' previous id (screenshot of both).
3. `route_manual restore` → Teams back as in step 1; the file is gone.
4. `route_manual route "CABLE Output" --mic` → Teams' input shows CABLE Output. Kill the driver mid-route (`taskkill /F /IM route_manual.exe` while it waits). `route_manual recover --mic` → Teams' mic back; `mic_route_restore.json` gone.
5. Cross-version (Q6): route with the driver, kill it, start the Python app → it restores (its `recover` at launch). Then let the Python app route (Qua cáp ảo on), kill it in Task Manager, `route_manual recover` → restored.
6. Note any step that fails, with the error text; a failure is a stop, not a pass.

## Definition of Done

- [x] README or docs/user-guide.md updated where user-visible behaviour changed — n/a: the Python app is untouched; `WinRouter` is not wired into `mt-cli` or a session (out of scope)
- [x] Screenshots of every window a UI change touches — n/a: no window changes (AC-012's screenshots wait for the manual check)
- [x] build.bat still builds when dependencies, imports or assets change — n/a: build.bat builds the Python app only; no dependency changed, `Cargo.toml` and `Cargo.lock` unchanged
- [x] User guide notes any new meeting data sent to a third party — n/a: nothing is sent anywhere

## Must never break

- `app.py`, `main.py` and every file under `mt/` stay as they are (rule 1); no event, setting, constant or golden output changes.
- No automated test changes a real per-app device, default device or volume, or reads, writes or deletes the real `route_restore.json` / `mic_route_restore.json` (rule 15; `.claude/rules/audio.md`). Only the fake `RouteOs` is ever asked to `set_output`.
- The backup is written **before** each change, on every path that changes a device: a new app sent, and the apps already sent moved to another cable (constitution IV).
- A backup the Python app wrote is restored by the Rust router, and a Rust-written backup is byte-for-byte what Python writes (Q6).
- Our own process and our own exe are never moved; with `only`, nothing outside it is moved.
- The session's routing tests (`crates/mt-engine/tests/session_apps.rs`, `session_mic.rs`) and `FakeRouter`'s tests keep passing unchanged; the `AppRouter` trait's signature does not change.
- A machine without devices never fails the suite: AC-011 says SKIP.

## Failure modes

- **Crash or kill between the backup write and the change, or mid-write:** the backup is written first (AC-001, AC-005); a torn write is P1's case (rename) and T-1's (malformed file).
- **Both versions running at once** (Python app and a Rust build) share the same two files and can overwrite each other's record. Not preventable without changing the Python app (rule 1); mitigation: AC-012 and the coexistence note in Handoff say not to run both at once. Proposal for later: none in this change.
- **A Windows update changes or removes the API:** the factory or a slot fails → `Failed` with the HRESULT, nothing changed, no backup left (AC-004); the session tells the user to set the device by hand (`routing.rs`). A changed vtable that still "succeeds" cannot be detected by Python either; AC-012 on danh-station is the check.
- **An app exits while being moved:** `get_output`/`set_output` fail for that pid; the other pids carry it, as Python (AC-004).
- **A device unplugged while apps are sent to it:** `restore` puts back what each had, whatever the current target (AC-003).
- **Concurrent use from two threads:** the router is `Send`, owned by one session object; the session already serializes route and restore (`routing.rs` / `mic.rs`). No internal lock beyond that.

## Out of scope

- When to route or restore (session, C35/C36: already ported against the trait).
- Wiring `WinRouter` into `mt-cli` or the Tauri app (the caller chooses the backup folder); only the manual driver if P2 is approved.
- `default_device(E_CAPTURE)` (no caller at the tag); `cable_mic` and `default_device` (C24).
- Per-app volume and the audio-session enumeration itself (C27).
- `FakeRouter::recover` not restoring the backup's target (C23 ticket R2-6) — unchanged.
- macOS (phase 3).

## Open questions (Dừng và hỏi), each with a proposal

1. **P1 — atomic backup write.** Proposal: yes, temp file + rename in the same folder, same bytes (Decisions).
2. **P2 — manual driver as a Cargo example.** Proposal: yes (Decisions). Without it AC-012 cannot be run until a later change wires the router into an app.
3. **GUID / interface signature.** No difference is planned: every IID, slot, parameter order and role order is copied from `mt/approute.py` and pinned by AC-010. If the build finds the `windows` crate forces a different signature, or the API needs a different IID on danh-station's build, the build stops and asks (prompt's stop) rather than adapting.
4. **Build order.** C27 must merge before this builds (session enumeration for `_playing`). Proposal: approve the plan now; the build starts after C27 merges.

## Tickets (Q8, for the product lead)

- **T-1** Python leaves a malformed backup in place forever and restores nothing from it (a crash mid-write is enough). Ported as is; P1 removes the torn-write cause in the Rust version only.
- **T-2** Python's `route` order of sent apps comes from a `set` of pids (hash order); Rust sorts by pid. Only the note's name order can differ.

## Review

**What fired:** Security (`Risk: high`) and Code (`## Public Surface` not none, `Risk: high`, a crash mid-write in the failure modes). High-risk M run unattended: the recommendation was taken (`state.py log`). UI did not fire.

**Round 1.**
- Security (`sdlc:code-reviewer`, opus): FAIL on S1. S1 (medium bug, raised to **high**: `restore` dropped an app's record when every put-back was refused, so the app stayed on the cable with no record: constitution IV), S2 (medium, unconfirmed: a half-applied `set_output`), S3, S4, S5 (low).
- Code (built-in `code-review high --max-findings all`, my ratings): CR1 **high** (eMultimedia set, eConsole refused: `route` dropped the record of an app already on the cable; = S2), CR3 **high** (= S1), CR2 medium bug (an unwritable backup failed `route` for an app not playing, so the session stopped trying the cable), CR5 medium bug (null factory pointer from a "successful" `RoGetActivationFactory` → UB; = S5), CR6/CR7 low bugs (a comment calling the pid order Python's; comments naming ticket ids), CR4 low not a bug.
- Fixed, test first (`tests/router_review.rs`): a refused `route` drops the record only when every process still reads as before (`unmoved`; a read error keeps it); `restore` drops it only when a put-back was accepted; the backup write error counts only for a playing app (still no record, no change); a null factory fails; comments fixed.

**Round 2 (closing check).** Security PASS (every round-1 class gone; F1 low unconfirmed = R2-1, F2/F3 comments). Code PASS: R2-1 medium bug (an app recorded but not moved was skipped by later routes as already sent), R2-2 low bug (a refused put-back of an app already back by itself was never dropped), R2-3 low bug (U+007F written raw; Python escapes it, Q6), R2-5 low (a test doc naming the review round). All fixed test first and closed by verify: apps recorded but not moved are kept apart and tried again on the next `route` with what they had before the first try; `restore` also drops a record whose app already reads `before`; `ensure_ascii` escapes everything past `~`.

**Tickets.**
- CR4: an app sent, then closed, misses a change of target and plays into the old cable when it starts again until a restore (Python's `route` does the same; Q8).
- S3: a pid reused by another program between listing and moving it would be moved without a record (Python has the same window).
- S4: `WinRouteOs` is exported (the read-only Windows test and the example use it); its `set_output` keeps no record. Not in the plan's Public Surface (deviation); narrow it when `WinRouter` is wired into an app.
- R2-4: `router::MIN_BUILD` / `router::supported_build` share names with `process::` ones (different builds); module-qualified, names from the approved plan.
- F2: `tests/router_windows.rs` has `expect("C24's device list")`, a message string in a locked test, not a comment.
- T-1, T-2 above.

**Drift.** Base moved from f0aae22 to 05824f7 (the merge of origin/main with C26/C27 before any C28 code); no dependency changed (`mt_core::pyjson` for the restore file as C27, `RoGetActivationFactory` through `windows::core::link!`, no new `windows` feature); the `RouteOs` seam gives machine facts and `Router` derives `_playing`/`_pids`/`endpoint_id`; `Router::new` takes the file path; a backup that cannot be written blocks that app's change; C27's atomic write moved into a shared `replace_file`; `each_session` made `pub(super)`; `tests/router.rs` rewritten once (the escapes in the Python literal had been turned into characters by the editor), red again at Base. All in `## Deviations`.

**Hardware and manual checks.** AC-011 ran read-only on this machine (endpoints, ids, `get_output` of our own process, session pids; no `set_output`). No automated test or agent called a real `set_output`, and `route_manual` was built but never run. AC-012 (manual, a meeting app in a call: route and restore both flows, kill while routed then recover, Python/Rust cross-recovery): **chưa làm** (rule 15, Q7). F-06 and F-12 stay "đạt một phần" until then.

**Lessons filed:** a line in `docs/sdlc/recurring-defects.md` (a restore record dropped while the OS change may still be in effect).
