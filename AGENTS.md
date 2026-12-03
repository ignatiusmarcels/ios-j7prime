# Working on the ON7XELTE port (Galaxy J7 Prime SM-G610F, Exynos 7870)

- Read `docs/j7prime-bringup.md` first and record new device boot/build evidence there before updating any external status.
- Never write `BOTA0`/`BOTA1` (`p1`–`p2`), `EFS` (`p3`), `CPEFS` (`p4`), `m9kefs1–3` (`p5`–`p7`), `PARAM` (`p9`), `RECOVERY` (`p11`), `RADIO` (`p14`), `PERSISTENT` (`p17`), `PERSDATA` (`p18`), or `STEADY` (`p19`). Keep verified TWRP backups of `EFS` and radio calibration partitions off the phone.
- Always ask the user before anything that flashes or wipes any partition on the device. Prefer an extent-pinned root image inside `/data` (dual-boot) or RAMDisk (`rd=md0`) unless the user explicitly approves formatting a partition.
- Never commit personal data (serial numbers, IMEIs, MAC addresses, local paths/IPs), vendor blobs, IPSWs, DMGs, or API keys.

## iOSOnAnd tracker

This port's per-phone status is on the iOSOnAnd tracker (https://hackios.appaiproxy.com/device/j7-prime), repo `ignatiusmarcels/ios-j7prime`, phone `j7-prime`.
Follow the `iosonand-tracker` skill (`.claude/skills/iosonand-tracker/SKILL.md`; latest at https://hackios.appaiproxy.com/SKILL.md):
- keep `cli.mjs` outside the repo (`~/.local/share/iosonand/cli.mjs`) and read/verify its `sha256` before running;
- ask the user once how tracker updates and release posts should go (`auto`, `ask`, `off` in `~/.config/iosonand/agent-prefs.json`) and update after a phone boot or release as they chose;
- always ask and show the file and caption before uploading any image or video (`--photo`, `media-upload`, `update` with files), even when updates are set to `auto`;
- never include personal data, vendor files or keys, and only claim what a log, capture or pushed doc shows (anything unproven stays `unknown`).

## Languages and crate imports

- Do not rewrite logic that already exists in popular `crates.io` libraries (`uefi`, `android-sparse`, `lzfse_rust`, `lzma-rs`, `flate2`, `zip`, `plist`, `simple_asn1`, `object`, `goblin`, `gimli`, `addr2line`, `macos-unifiedlogs`, `ureq`, `clap`, `sha2`, etc.) or in MIT crates from `akshaynexus/OneiOS` (`oneios-image`, `oneios-imagebuild`, `oneios-tweaks`, `oneios-ios`, `oneios-sym`, `oneios-ksym`, `oneios-log`, `oneios-ioslog`, `oneios-a64`, `oneios-prelink`, `oneios-kernel`, `oneios-phone`, `oneios-common`, etc.) and `akshaynexus/iOSPlus10` (`op10tool`).
- Import existing crates via Cargo first (`oneios-* = { git = "https://github.com/akshaynexus/OneiOS", rev = "<commit>" }`) and install/call `oneios-tool` and `op10tool` via `cargo install --git` rather than reimplementing their functionality.
- Write new host/boot/packaging tools and driver logic in Rust (adding subcommands in `tools/j7tool/`), keeping licenses and crediting every imported or reused crate/repo.
- Use C or C++ only where Rust cannot go: XNU itself, IOKit's C++ interfaces, `shim/j7prime/` assembly/C entry, patches to existing C/C++ code (e.g., Mesa/EAGL), and vendor ABIs. No Python in anything that ships or runs on the device; Python is acceptable only for small host dev scripts.
- Check licenses before reusing any code: Linux/LineageOS GPL-2.0 drivers (`cod3026x`, `brcmfmac`, `s2mu005`, `decon`) are hardware register references only and must never be copied into APSL/MIT files.

# Working on the HEROLTE port (Galaxy S7 SM-G930F, Exynos 8890)

- Read `HEROLTE_PROGRESS.md` and `docs/herolte-bringup.md` first; record new device evidence in the former. The A5XELTE files below are the reference implementation this port adapts.
- XNU trials may write only BOOT (`/dev/block/platform/155a0000.ufs/by-name/BOOT`). Keep the stock BOOT and a TWRP backup of EFS (IMEI) off the phone; never write EFS, RECOVERY or the bootloader partitions. Confirm every other partition write with the user first.

# Working on the A5XELTE fork

- For Samsung SM-A510F work, read `A5XELTE_PROGRESS.md` and `docs/a5xelte-migration-map.md` first. Record new device evidence in the former and commit completed changes. Keep private VM addresses, passwords, device dumps and downloaded Apple binaries out of git.
- Preserve recovery p11, EFS p3 and the existing Linux BOOT checkpoint. Current XNU trials may write only the explicitly authorized BOOT p10; the donor's Xiaomi `fastboot` and USERDATA instructions are not A5XELTE instructions.
- Keep build success, recovered kernel markers, physical screen reports and iOS runtime behavior as separate claims. `NOTES.md` below is SWEET donor history; do not edit it to imply Samsung behavior.

## Original SWEET contributor instructions (donor reference)

- Read `NOTES.md` before starting; it contains the project goal, hardware facts,
  current blocker, local artifact locations and the next concrete action.
- The user switches agents frequently. Update the active handoff in `NOTES.md`
  after each milestone and before stopping. Record commits, CI run IDs, exact
  build/boot results and unfinished work. Distinguish observations from guesses.
- Commit completed changes. Use `gh` for GitHub Actions kernel builds and logs.
  Local single-file cross-compiles are useful before spending a CI run.
- Device bring-up uses temporary `fastboot boot` images. Preserve the Android
  installation and partition backups. The user approved (2026-10-15) using
  internal UFS for iOS and said Android may be deleted: the iOS root goes
  into the existing `userdata` partition (no GPT changes). Keep bootloaders,
  recovery, modem, persist and the backups intact, and confirm each
  destructive step with the user before running it.
- Keep device dumps, serial numbers and downloaded Apple artifacts out of git.
